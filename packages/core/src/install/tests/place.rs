use std::cell::RefCell;
use std::path::Path;

use super::*;
use crate::cache::link::Pending;
use crate::game_folder::baseline::{Baseline, Hashes};
use crate::game_folder::placed::Placed;
use crate::install::checks::refuse_drop_ins;
use crate::install::copy::{Copied, Linker, copy_report};
use crate::platform::disk::Volume;

const GVDB: &str = "game_package/gamedatabases/gamedatabases.2025.bin";
const UI: &str = "2025_asset_groups/ui_package/flow_frontend.erp";
const FIRST: &str = "2025_asset_groups/ui_package/first.erp";
const SECOND: &str = "2025_asset_groups/ui_package/second.erp";
const MAP: &str = "2025_asset_groups/environment_package/tracks/okayama/wep/okayama_common.erp";
const MAP_AI: &str = "2025_asset_groups/environment_package/tracks/okayama/ai/okayama_ai.erp";
const CORE: &str = "swofty/addons/core/swofty_core.dll";
const CONFIG: &str = "swofty/addons/a.b/config.json";
const REG: &str = "WINE REGISTRY Version 2\n\n[Software\\\\Wine] 1700000000\n\"Version\"=\"win10\"\n";

struct Fixture {
    root: PathBuf,
    game: PathBuf,
    data: PathBuf,
    built: PathBuf,
    loose: PathBuf,
    reg: PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("swofty-place-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        let f = Self {
            game: root.join("game"),
            data: root.join("data"),
            built: root.join("data/cache/overlay/MODDED/0123456789abcdef"),
            loose: root.join("loose"),
            reg: root.join("pfx/user.reg"),
            root,
        };
        for (rel, body) in [("F1_25.exe", "exe-v1"), (GVDB, "db-v1"), (UI, "ui-v1")] {
            put(&f.game.join(rel), body);
        }
        put(&f.reg, REG);
        f
    }

    fn game(&self) -> Game {
        Game {
            dir: self.game.clone(),
            user_reg: Some(self.reg.clone()),
            identity: Identity::detect(&self.game, Some(1)).unwrap(),
        }
    }

    fn built(&self, rel: &str, body: &str) -> PathBuf {
        let at = self.built.join(rel);
        put(&at, body);
        at
    }

    fn loose(&self, rel: &str, body: &str) -> PathBuf {
        let at = self.loose.join(rel);
        put(&at, body);
        at
    }

    fn plan(&self) -> Plan {
        Plan {
            profile: "MODDED".into(),
            data: BTreeMap::new(),
            added: BTreeMap::new(),
            loader: BTreeMap::new(),
            registry_override: false,
        }
    }

    fn snapshot(&self) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        walk(&self.game, &self.game, &mut out);
        out.retain(|k, _| !k.starts_with("swofty-cache"));
        out.insert("<user.reg>".into(), std::fs::read_to_string(&self.reg).unwrap());
        out
    }

    fn read(&self, rel: &str) -> Option<String> {
        std::fs::read_to_string(self.game.join(rel)).ok()
    }

    fn rolled_back(&self, game: &Game, original: &BTreeMap<String, String>) {
        Installer::new(&self.data, game).roll_back(false).unwrap();
        assert_eq!(&self.snapshot(), original);
        assert!(Journal::open(&self.data).unwrap().is_empty());
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.root).ok();
    }
}

fn put(path: &Path, body: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, body).unwrap();
}

fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<String, String>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        let rel = p.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/");
        if p.is_dir() {
            out.insert(format!("{rel}/"), String::new());
            walk(base, &p, out);
        } else {
            out.insert(rel, std::fs::read_to_string(&p).unwrap_or_default());
        }
    }
}

fn roomy(_: &Path) -> Option<u64> {
    Some(1 << 40)
}

fn one(_: &Path) -> Option<Volume> {
    Some(Volume {
        id: "one".into(),
        name: "one".into(),
    })
}

fn installer<'a>(f: &'a Fixture, game: &'a Game, out: &'a dyn Fn(&str)) -> Installer<'a> {
    Installer {
        out,
        free_space: roomy,
        volume: one,
        copy_only: false,
        ..Installer::new(&f.data, game)
    }
}

fn mode_line(lines: &[String]) -> &str {
    let modes: Vec<&String> = lines
        .iter()
        .filter(|l| l.starts_with("installing: ") && l.contains(" file(s) linked, "))
        .collect();
    assert_eq!(modes.len(), 1, "{lines:?}");
    modes[0]
}

#[test]
fn the_journal_lists_the_replacements_then_each_new_folder_and_file_then_the_override() {
    let f = Fixture::new("order");
    let game = f.game();
    let original = f.snapshot();
    let mut plan = f.plan();
    plan.data.insert(UI.into(), f.built(UI, "ui-modded"));
    plan.data.insert(GVDB.into(), f.built(GVDB, "db-modded"));
    plan.added.insert(MAP_AI.into(), f.built(MAP_AI, "ai"));
    plan.added.insert(MAP.into(), f.built(MAP, "map"));
    plan.loader.insert(PROXY.into(), f.loose("proxy", "proxy"));
    plan.loader.insert(CORE.into(), f.loose("core", "core"));
    plan.registry_override = true;
    let inst = Installer {
        stop_after: Some(0),
        ..installer(&f, &game, &quiet)
    };
    let err = inst.apply(&plan).unwrap_err();
    assert_eq!(
        err.to_string(),
        Error::Other("stopped after 0 step(s)".into()).to_string()
    );
    assert_eq!(f.snapshot(), original);
    let open = Journal::open(&f.data).unwrap();
    assert_eq!(open.len(), 1);
    let j = &open[0];
    assert_eq!(j.game.as_deref(), Some(f.game.as_path()));
    let steps: Vec<(Op, &str)> = j.entries.iter().map(|e| (e.op, e.path.as_str())).collect();
    let reg = f.reg.display().to_string();
    assert_eq!(
        steps,
        [
            (Op::ReplaceFile, UI),
            (Op::ReplaceFile, GVDB),
            (Op::CreateDir, "2025_asset_groups/environment_package"),
            (Op::CreateDir, "2025_asset_groups/environment_package/tracks"),
            (
                Op::CreateDir,
                "2025_asset_groups/environment_package/tracks/okayama"
            ),
            (
                Op::CreateDir,
                "2025_asset_groups/environment_package/tracks/okayama/ai"
            ),
            (Op::CreateFile, MAP_AI),
            (
                Op::CreateDir,
                "2025_asset_groups/environment_package/tracks/okayama/wep"
            ),
            (Op::CreateFile, MAP),
            (Op::CreateDir, "swofty"),
            (Op::CreateDir, "swofty/addons"),
            (Op::CreateDir, "swofty/addons/core"),
            (Op::CreateFile, CORE),
            (Op::CreateFile, crate::stdlib::state::FILE),
            (Op::CreateFile, PROXY),
            (Op::RegistryOverride, reg.as_str()),
        ]
    );
    for e in &j.entries {
        assert_eq!(e.state, crate::game_folder::journal::State::Pending, "{}", e.path);
        match e.op {
            Op::ReplaceFile => {
                let stock = if e.path == UI { "ui-v1" } else { "db-v1" };
                assert_eq!(e.before.as_deref(), Some(sha256_bytes(stock.as_bytes()).as_str()));
                assert_eq!(
                    e.after.as_deref(),
                    Some(sha256_bytes(std::fs::read(&plan.data[&e.path]).unwrap().as_slice()).as_str())
                );
            }
            Op::CreateDir => assert_eq!((e.before.as_deref(), e.after.as_deref()), (None, None)),
            Op::CreateFile => assert!(e.before.is_none() && e.after.is_some(), "{}", e.path),
            Op::RegistryOverride => {
                assert_eq!(e.before.as_deref(), Some(sha256_bytes(REG.as_bytes()).as_str()));
                let added = add_override(REG).unwrap();
                assert_eq!(e.after.as_deref(), Some(sha256_bytes(added.as_bytes()).as_str()));
            }
        }
    }
    let placed = Placed::load(&f.data).unwrap();
    assert!(placed.get(UI).unwrap().replaced && placed.get(GVDB).unwrap().replaced);
    for rel in [MAP, MAP_AI, CORE, PROXY, crate::stdlib::state::FILE] {
        assert!(!placed.get(rel).unwrap().replaced, "{rel}");
    }
    assert_eq!(placed.registry.as_deref(), Some(reg.as_str()));
    assert!(f.data.join("state/core-state.json").is_file());
    f.rolled_back(&game, &original);
}

#[test]
fn a_new_file_that_cannot_be_copied_stops_the_install_and_the_rollback_clears_the_rest() {
    let f = Fixture::new("create-fails");
    let game = f.game();
    let original = f.snapshot();
    let mut plan = f.plan();
    plan.data.insert(GVDB.into(), f.built(GVDB, "db-modded"));
    plan.added.insert(FIRST.into(), f.built(FIRST, "first"));
    plan.added.insert(SECOND.into(), f.built(SECOND, "second"));
    let second = plan.added[SECOND].clone();
    let progress = |done: usize, _: usize| {
        if done == 2 {
            std::fs::remove_file(&second).unwrap();
        }
    };
    let inst = Installer {
        progress: &progress,
        copy_only: true,
        ..installer(&f, &game, &quiet)
    };
    let err = inst.apply(&plan).unwrap_err();
    assert!(
        matches!(&err, Error::Other(t) if t.contains(&second.display().to_string())),
        "{err}"
    );
    assert_eq!(f.read(GVDB).as_deref(), Some("db-modded"));
    assert_eq!(f.read(FIRST).as_deref(), Some("first"));
    assert_eq!(f.read(SECOND), None);
    let open = Journal::open(&f.data).unwrap();
    let states: Vec<(&str, crate::game_folder::journal::State)> = open[0]
        .entries
        .iter()
        .map(|e| (e.path.as_str(), e.state))
        .collect();
    use crate::game_folder::journal::State::Pending;
    assert_eq!(states, [(GVDB, Pending), (FIRST, Pending), (SECOND, Pending)]);
    f.rolled_back(&game, &original);
}

#[test]
fn a_replaced_file_whose_built_source_vanishes_names_the_source_and_the_stock_file_comes_back() {
    let f = Fixture::new("replace-source-gone");
    let game = f.game();
    let original = f.snapshot();
    let mut plan = f.plan();
    plan.data.insert(UI.into(), f.built(UI, "ui-modded"));
    plan.data.insert(GVDB.into(), f.built(GVDB, "db-modded"));
    let gvdb = plan.data[GVDB].clone();
    let progress = |done: usize, _: usize| {
        if done == 1 {
            std::fs::remove_file(&gvdb).ok();
        }
    };
    let lines = RefCell::new(Vec::new());
    let out = |l: &str| lines.borrow_mut().push(l.to_owned());
    let inst = Installer {
        progress: &progress,
        copy_only: true,
        ..installer(&f, &game, &out)
    };
    let err = inst.apply(&plan).unwrap_err();
    let text = err.to_string();
    assert!(matches!(err, Error::Other(_)), "{text}");
    assert!(text.contains(&gvdb.display().to_string()), "{text}");
    assert!(!text.contains(&f.game.join(GVDB).display().to_string()), "{text}");
    assert!(
        text.contains("disappeared before it could be put in the game folder"),
        "{text}"
    );
    assert!(text.contains("antivirus"), "{text}");
    assert!(
        lines
            .borrow()
            .iter()
            .any(|l| l.contains("is gone") && l.contains("route copy")),
        "{:?}",
        lines.borrow()
    );
    f.rolled_back(&game, &original);
    assert_eq!(f.read(GVDB).as_deref(), Some("db-v1"));
}

#[test]
fn every_file_linked_straight_from_the_build_says_hard_links() {
    let f = Fixture::new("hard-links");
    let game = f.game();
    let mut plan = f.plan();
    plan.data.insert(GVDB.into(), f.built(GVDB, "db-modded"));
    plan.added.insert(FIRST.into(), f.built(FIRST, "first"));
    let lines = RefCell::new(Vec::new());
    let out = |l: &str| lines.borrow_mut().push(l.to_owned());
    installer(&f, &game, &out).apply(&plan).unwrap();
    assert_eq!(
        mode_line(&lines.borrow()),
        "installing: hard links; 2 file(s) linked, 0 copied"
    );
    assert_eq!(f.read(FIRST).as_deref(), Some("first"));
}

#[test]
fn after_a_link_fails_the_rest_are_copied_and_the_mode_says_why() {
    for cached in [false, true] {
        let f = Fixture::new(if cached { "cache-link-fails" } else { "link-fails" });
        let game = f.game();
        let mut plan = f.plan();
        for (rel, body) in [(FIRST, "first"), (SECOND, "second")] {
            let src = if cached {
                f.loose(rel, body)
            } else {
                f.built(rel, body)
            };
            plan.added.insert(rel.into(), src);
        }
        let in_the_way = f.game.join(SECOND);
        let progress = |done: usize, _: usize| {
            if done == 1 {
                put(&in_the_way, "in the way");
            }
        };
        let lines = RefCell::new(Vec::new());
        let out = |l: &str| lines.borrow_mut().push(l.to_owned());
        let inst = Installer {
            progress: &progress,
            ..installer(&f, &game, &out)
        };
        inst.apply(&plan).unwrap();
        assert_eq!(f.read(FIRST).as_deref(), Some("first"));
        assert_eq!(f.read(SECOND).as_deref(), Some("second"));
        let lines = lines.borrow();
        let line = mode_line(&lines);
        let why = if cached {
            "link cache link failed"
        } else {
            "hard link failed"
        };
        assert!(line.starts_with(&format!("installing: copy ({why}: ")), "{line}");
        assert!(line.ends_with("); 1 file(s) linked, 1 copied"), "{line}");
    }
}

#[test]
fn loose_files_without_room_for_the_cache_are_copied_and_the_mode_says_why() {
    let f = Fixture::new("no-cache");
    let game = f.game();
    let mut plan = f.plan();
    plan.added.insert(FIRST.into(), f.loose(FIRST, "first"));
    let lines = RefCell::new(Vec::new());
    let out = |l: &str| lines.borrow_mut().push(l.to_owned());
    let inst = Installer {
        free_space: |_| Some(1 << 20),
        ..installer(&f, &game, &out)
    };
    inst.apply(&plan).unwrap();
    assert_eq!(f.read(FIRST).as_deref(), Some("first"));
    let lines = lines.borrow();
    let line = mode_line(&lines);
    assert!(
        line.starts_with("installing: copy (link cache unavailable: "),
        "{line}"
    );
    assert!(line.ends_with("); 0 file(s) linked, 1 copied"), "{line}");
}

#[test]
fn an_override_alone_has_no_build_output_to_link() {
    let f = Fixture::new("override-only");
    let game = f.game();
    let mut plan = f.plan();
    plan.registry_override = true;
    let lines = RefCell::new(Vec::new());
    let out = |l: &str| lines.borrow_mut().push(l.to_owned());
    installer(&f, &game, &out).apply(&plan).unwrap();
    assert_eq!(
        mode_line(&lines.borrow()),
        "installing: copy (no build output to link); 0 file(s) linked, 0 copied"
    );
    assert!(has_override(&std::fs::read_to_string(&f.reg).unwrap()));
}

#[test]
fn a_refused_plan_opens_no_journal_and_changes_nothing() {
    for case in ["drop-in", "missing", "leftover"] {
        let f = Fixture::new(case);
        let game = f.game();
        let mut plan = f.plan();
        match case {
            "drop-in" => {
                let rel = crate::game_folder::stock::UPSCALER_DROP_INS[0];
                plan.added.insert(rel.into(), f.built(rel, "dll"));
            }
            "missing" => {
                std::fs::remove_file(f.game.join(UI)).unwrap();
                plan.data.insert(UI.into(), f.built(UI, "ui-modded"));
            }
            _ => {
                put(&f.game.join(FIRST), "the player's");
                plan.added.insert(FIRST.into(), f.built(FIRST, "first"));
            }
        }
        plan.registry_override = true;
        let original = f.snapshot();
        let err = installer(&f, &game, &quiet).apply(&plan).unwrap_err();
        let refused = match case {
            "drop-in" => matches!(err, Error::Resolve(_)),
            "missing" => matches!(&err, Error::MissingStock { files, .. } if files == &[UI.to_owned()]),
            _ => matches!(&err, Error::Leftovers(c) if c.len() == 1 && !c[0].owned && !c[0].replaced),
        };
        assert!(refused, "{case}: {err}");
        assert_eq!(f.snapshot(), original, "{case}");
        assert!(Journal::open(&f.data).unwrap().is_empty(), "{case}");
        assert!(Placed::load(&f.data).unwrap().get(FIRST).is_none(), "{case}");
    }
}

#[test]
fn the_copy_report_names_how_the_files_were_placed() {
    let c = |linked, placed, link_failure: Option<&str>, cached, cache_failure: Option<&str>| Copied {
        linked,
        from_cache: linked.min(1),
        placed,
        link_failure: link_failure.map(str::to_owned),
        cached,
        cache_failure: cache_failure.map(str::to_owned),
    };
    for (copied, copy_only, line) in [
        (
            c(0, 3, None, None, None),
            true,
            "installing: copy (SWOFTY_INSTALL_COPY=1); 0 file(s) linked, 3 copied",
        ),
        (
            c(1, 3, Some("denied"), Some((1, 0)), None),
            false,
            "installing: copy (link cache link failed: denied); 1 file(s) linked, 2 copied",
        ),
        (
            c(2, 3, None, Some((1, 4)), None),
            false,
            "installing: 2 linked (1 from the link cache: 1 copied into it, 4 reused), 1 copied",
        ),
        (
            c(0, 3, None, None, Some("no room")),
            false,
            "installing: copy (link cache unavailable: no room); 0 file(s) linked, 3 copied",
        ),
        (
            c(2, 3, Some("denied"), None, Some("no room")),
            false,
            "installing: copy (hard link failed: denied); 2 file(s) linked, 1 copied",
        ),
        (
            c(0, 0, None, None, None),
            false,
            "installing: copy (no build output to link); 0 file(s) linked, 0 copied",
        ),
        (
            c(3, 3, None, None, Some("no room")),
            false,
            "installing: hard links; 3 file(s) linked, 0 copied",
        ),
    ] {
        assert_eq!(copy_report(&copied, copy_only), line, "{copied:?}");
    }
}

#[test]
fn the_linker_links_build_output_and_cached_copies_until_a_link_fails() {
    let f = Fixture::new("linker");
    let (outside, cached) = (f.loose("outside", "x"), f.loose("cached", "c"));
    let mut linker = Linker {
        via: BTreeMap::from([("in/cache.erp".to_owned(), cached)]),
        built: f.built.clone(),
        on: true,
        from_cache: 0,
        failure: None,
    };
    std::fs::create_dir_all(&f.game).unwrap();
    let at = |name: &str| f.game.join(name);
    assert!(!linker.link("outside.erp", &outside, &at("outside.erp"), false));
    assert!(!at("outside.erp").exists() && linker.on);
    assert!(linker.link("built.erp", &f.built("b", "b"), &at("built.erp"), false));
    assert!(linker.link("in/cache.erp", &outside, &at("cache.erp"), false));
    assert_eq!(std::fs::read_to_string(at("cache.erp")).unwrap(), "c");
    assert_eq!(linker.from_cache, 1);
    assert!(!linker.link("again.erp", &f.built("b", "b"), &at("built.erp"), false));
    assert!(!linker.on && linker.failure.is_some());
    assert!(!linker.link("later.erp", &f.built("l", "l"), &at("later.erp"), false));
    assert!(!at("later.erp").exists());
}

#[test]
fn any_upscaler_drop_in_in_a_plan_refuses_it() {
    let f = Fixture::new("drop-ins");
    let rel = crate::game_folder::stock::UPSCALER_DROP_INS[0];
    for at in 0..3 {
        let mut plan = f.plan();
        plan.data.insert(GVDB.into(), f.built(GVDB, "db"));
        let into = [&mut plan.data, &mut plan.added, &mut plan.loader];
        into.into_iter()
            .nth(at)
            .unwrap()
            .insert(rel.to_ascii_uppercase(), f.built(rel, "dll"));
        let err = refuse_drop_ins(&plan).unwrap_err();
        assert!(err.to_string().contains("upscaler drop-in"), "{err}");
    }
    let mut plan = f.plan();
    plan.added.insert(format!("bin/{rel}"), f.built(rel, "dll"));
    refuse_drop_ins(&plan).unwrap();
}

fn apart(path: &Path) -> Option<Volume> {
    let id = if path.components().any(|c| c.as_os_str() == "data") {
        "data"
    } else {
        "game"
    };
    Some(Volume {
        id: id.into(),
        name: id.into(),
    })
}

fn hashes(f: &Fixture) -> Hashes {
    Hashes::open(f.root.join("hashes.json"))
}

#[test]
fn the_free_space_check_counts_only_the_files_the_link_cache_lacks() {
    let f = Fixture::new("space-cache");
    let game = f.game();
    let mut plan = f.plan();
    plan.data.insert(GVDB.into(), f.built(GVDB, "db-modded"));
    plan.added.insert(FIRST.into(), f.built(FIRST, "first"));
    plan.added.insert(SECOND.into(), f.loose(SECOND, "second"));
    let lines = RefCell::new(Vec::new());
    let out = |l: &str| lines.borrow_mut().push(l.to_owned());
    let inst = Installer {
        volume: apart,
        ..installer(&f, &game, &out)
    };
    let copying = ("db-modded".len() - "db-v1".len() + "first".len() + "second".len()) as u64;
    let every = ("db-modded".len() + "first".len() + "second".len()) as u64;
    let baseline = inst.baseline().unwrap();
    let empty = Pending {
        copies: every,
        frees: 0,
    };
    assert_eq!(inst.linking(&plan, &mut hashes(&f)), Some((empty, copying)));
    assert_eq!(
        inst.need(&plan, &baseline, inst.linking(&plan, &mut hashes(&f))),
        Some(inst.space(&plan, &baseline)),
        "an empty cache needs room for every copy"
    );

    inst.apply(&plan).unwrap();
    inst.roll_back(false).unwrap();
    let full = Pending::default();
    assert_eq!(inst.linking(&plan, &mut hashes(&f)), Some((full, copying)));

    plan.added.insert(FIRST.into(), f.built(FIRST, "first, changed"));
    let changed = Pending {
        copies: "first, changed".len() as u64,
        frees: 0,
    };
    let copying = copying + ", changed".len() as u64;
    assert_eq!(inst.linking(&plan, &mut hashes(&f)), Some((changed, copying)));

    plan.added.remove(SECOND);
    let gone = Pending {
        copies: changed.copies,
        frees: "second".len() as u64,
    };
    let copying = copying - "second".len() as u64;
    assert_eq!(inst.linking(&plan, &mut hashes(&f)), Some((gone, copying)));
}

#[test]
fn files_linked_straight_from_the_build_need_no_room_on_the_game_drive() {
    let f = Fixture::new("space-straight");
    let game = f.game();
    let mut plan = f.plan();
    plan.data.insert(GVDB.into(), f.built(GVDB, "db-modded"));
    plan.added.insert(FIRST.into(), f.built(FIRST, "first"));
    let out = |_: &str| {};
    let inst = installer(&f, &game, &out);
    assert_eq!(
        inst.linking(&plan, &mut hashes(&f)),
        Some((Pending::default(), 0))
    );
    plan.added.insert(SECOND.into(), f.loose(SECOND, "second"));
    let loose = Pending {
        copies: "second".len() as u64,
        frees: 0,
    };
    assert_eq!(
        inst.linking(&plan, &mut hashes(&f)),
        Some((loose, "second".len() as u64))
    );
    let baseline = inst.baseline().unwrap();
    let copy_only = Installer {
        copy_only: true,
        ..installer(&f, &game, &out)
    };
    assert_eq!(
        copy_only.need(&plan, &baseline, copy_only.linking(&plan, &mut hashes(&f))),
        None
    );
    let unknown = Installer {
        volume: |_| None,
        ..installer(&f, &game, &out)
    };
    assert_eq!(
        unknown.need(&plan, &baseline, unknown.linking(&plan, &mut hashes(&f))),
        None
    );
}

fn no_links(_: &Path) -> Option<String> {
    Some("Incorrect function.".into())
}

#[test]
fn a_game_drive_that_cannot_hard_link_gets_no_link_cache() {
    let f = Fixture::new("space-no-links");
    let game = f.game();
    let mut plan = f.plan();
    plan.added.insert(FIRST.into(), f.built(FIRST, "first"));
    plan.added.insert(SECOND.into(), f.loose(SECOND, "second"));
    let stale = crate::cache::link::root(&game.dir).join(FIRST);
    std::fs::create_dir_all(stale.parent().unwrap()).unwrap();
    std::fs::write(&stale, "stale").unwrap();
    let lines = RefCell::new(Vec::new());
    let out = |l: &str| lines.borrow_mut().push(l.to_owned());
    let inst = Installer {
        volume: apart,
        unlinkable: no_links,
        ..installer(&f, &game, &out)
    };
    let copying = ("first".len() + "second".len()) as u64;
    let every = Pending {
        copies: copying,
        frees: "stale".len() as u64,
    };
    assert_eq!(inst.linking(&plan, &mut hashes(&f)), Some((every, copying)));
    inst.apply(&plan).unwrap();
    assert_eq!(f.read(FIRST).as_deref(), Some("first"));
    assert_eq!(f.read(SECOND).as_deref(), Some("second"));
    assert!(!crate::cache::link::root(&game.dir).exists());
    assert!(
        lines
            .borrow()
            .iter()
            .any(|l| l
                .starts_with("installing: copy (link cache unavailable: the game drive cannot hard link"))
    );
}

#[test]
fn a_drive_that_hard_links_is_left_without_probe_files() {
    let f = Fixture::new("link-probe");
    let game = f.game();
    let before = f.snapshot();
    assert_eq!(crate::cache::link::unlinkable(&game.dir), None);
    assert_eq!(f.snapshot(), before);
}

static FREE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn free(_: &Path) -> Option<u64> {
    Some(FREE.load(std::sync::atomic::Ordering::SeqCst))
}

#[test]
fn a_play_the_drive_cannot_hold_is_refused_with_the_drive_what_it_needs_and_what_is_free() {
    let f = Fixture::new("space-refused");
    let game = f.game();
    let original = f.snapshot();
    let mut plan = f.plan();
    plan.data.insert(GVDB.into(), f.built(GVDB, "db-modded"));
    plan.added.insert(SECOND.into(), f.loose(SECOND, "second"));
    let out = |_: &str| {};
    let inst = Installer {
        volume: apart,
        free_space: free,
        ..installer(&f, &game, &out)
    };
    let baseline = inst.baseline().unwrap();
    let need = inst
        .need(&plan, &baseline, inst.linking(&plan, &mut hashes(&f)))
        .unwrap();
    let (_, volume, bytes) = need[0].clone();
    FREE.store(bytes - 1, std::sync::atomic::Ordering::SeqCst);
    match inst.apply(&plan).unwrap_err() {
        Error::NoSpace {
            drive,
            need: asked,
            free,
        } => {
            assert_eq!(
                (drive.as_str(), asked, free),
                (volume.name.as_str(), bytes, bytes - 1)
            );
            let colon = if drive.ends_with(':') { "" } else { ":" };
            assert_eq!(
                Error::NoSpace {
                    drive: drive.clone(),
                    need: asked,
                    free
                }
                .to_string(),
                format!(
                    "not enough free space on {drive}{colon} this profile needs about {} GB, {} GB free",
                    crate::platform::disk::gb(bytes),
                    crate::platform::disk::gb(bytes - 1)
                )
            );
        }
        e => panic!("{e}"),
    }
    assert_eq!(f.snapshot(), original);
    assert!(Journal::open(&f.data).unwrap().is_empty());
    FREE.store(bytes, std::sync::atomic::Ordering::SeqCst);
    inst.apply(&plan).unwrap();
    assert_eq!(f.read(SECOND).as_deref(), Some("second"));
}

static LEFT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn left(_: &Path) -> Option<u64> {
    Some(LEFT.load(std::sync::atomic::Ordering::SeqCst))
}

#[test]
fn an_install_that_leaves_f1_25_too_little_room_to_start_changes_nothing_and_says_how_much_is_missing() {
    let f = Fixture::new("space-start");
    let game = f.game();
    let original = f.snapshot();
    let mut plan = f.plan();
    plan.data.insert(GVDB.into(), f.built(GVDB, "db-modded"));
    plan.added.insert(SECOND.into(), f.loose(SECOND, "second"));
    let out = |_: &str| {};
    let keep = crate::data::space::GAME_NEEDS;
    let inst = Installer {
        copy_only: true,
        free_space: left,
        keep_free: Some((game.dir.clone(), keep)),
        ..installer(&f, &game, &out)
    };
    let baseline = inst.baseline().unwrap();
    let writes: u64 = inst.space(&plan, &baseline).iter().map(|(_, _, n)| n).sum();
    LEFT.store(keep + writes - 1, std::sync::atomic::Ordering::SeqCst);
    match inst.apply(&plan).unwrap_err() {
        Error::NoRoomToStart { drive, left, short } => {
            assert_eq!((drive.as_str(), left, short), ("one", keep - 1, 1))
        }
        e => panic!("{e}"),
    }
    assert_eq!(f.snapshot(), original);
    assert!(Journal::open(&f.data).unwrap().is_empty());
    LEFT.store(keep + writes, std::sync::atomic::Ordering::SeqCst);
    inst.apply(&plan).unwrap();
    assert_eq!(f.read(SECOND).as_deref(), Some("second"));
}

/// What `inst` says stays free on the game's drive after it installs `plan`.
fn stays_free(inst: &Installer, plan: &Plan, f: &Fixture, stash: bool) -> i128 {
    let baseline = inst.baseline().unwrap();
    let linking = inst.linking(plan, &mut hashes(f));
    inst.left_on(&f.game, plan, &baseline, linking, stash).unwrap().1
}

fn tight(_: &Path) -> Option<u64> {
    Some(1 << 30)
}

/// The state files an install of `files` files writes in the data folder.
fn state(files: u64) -> i128 {
    i128::from(files * crate::install::apply::STATE_PER_FILE)
}

#[test]
fn originals_replaced_by_direct_links_count_as_freed_unless_they_are_kept() {
    let f = Fixture::new("left-direct");
    let game = f.game();
    let original = "x".repeat(1 << 20);
    put(&f.game.join(GVDB), &original);
    let mut plan = f.plan();
    plan.data.insert(GVDB.into(), f.built(GVDB, "db-modded"));
    let out = |_: &str| {};
    let inst = Installer {
        free_space: tight,
        ..installer(&f, &game, &out)
    };
    let (free, size) = (1i128 << 30, original.len() as i128);
    assert_eq!(
        stays_free(&inst, &plan, &f, false),
        free - state(1),
        "the first backup takes what deleting the original frees"
    );
    let roomy = installer(&f, &game, &out);
    roomy.apply(&plan).unwrap();
    roomy.roll_back(false).unwrap();
    assert_eq!(stays_free(&inst, &plan, &f, false), free + size - state(1));
    assert_eq!(stays_free(&inst, &plan, &f, true), free - state(1));
    let keeping = |keep: i128| Installer {
        keep_free: Some((f.game.clone(), keep as u64)),
        free_space: tight,
        ..installer(&f, &game, &out)
    };
    assert!(matches!(
        keeping(free + size - state(1) + 1).apply(&plan).unwrap_err(),
        Error::NoRoomToStart { short: 1, .. }
    ));
    keeping(free + size - state(1)).apply(&plan).unwrap();
}

#[test]
fn a_cache_no_file_goes_through_any_more_counts_as_freed() {
    let f = Fixture::new("left-stale");
    let game = f.game();
    let mut plan = f.plan();
    plan.added.insert(FIRST.into(), f.built(FIRST, "first"));
    put(&crate::cache::link::root(&game.dir).join(SECOND), "stale");
    let out = |_: &str| {};
    let inst = Installer {
        free_space: tight,
        ..installer(&f, &game, &out)
    };
    assert_eq!(stays_free(&inst, &plan, &f, false), (1 << 30) + 5 - state(1));
}

#[test]
fn a_partly_filled_cache_takes_what_it_lacks_or_every_copy_when_that_has_no_room() {
    let f = Fixture::new("left-partly");
    let game = f.game();
    let mut plan = f.plan();
    plan.data.insert(GVDB.into(), f.built(GVDB, "db-modded"));
    plan.added.insert(FIRST.into(), f.built(FIRST, "first"));
    let out = |_: &str| {};
    let roomy_drive = Installer {
        volume: apart,
        ..installer(&f, &game, &out)
    };
    roomy_drive.apply(&plan).unwrap();
    roomy_drive.roll_back(false).unwrap();
    plan.added.insert(SECOND.into(), f.built(SECOND, "second"));
    assert_eq!(stays_free(&roomy_drive, &plan, &f, false), (1 << 40) - 6 + 5);
    assert_eq!(stays_free(&roomy_drive, &plan, &f, true), (1 << 40) - 6);
    let tight_drive = Installer {
        volume: apart,
        free_space: tight,
        ..installer(&f, &game, &out)
    };
    assert_eq!(
        stays_free(&tight_drive, &plan, &f, false),
        (1 << 30) - (9 + 5 + 6) + 5
    );
}

#[test]
fn an_install_on_another_drive_leaves_the_start_drive_as_it_is() {
    let f = Fixture::new("space-elsewhere");
    let game = f.game();
    let mut plan = f.plan();
    plan.added.insert(SECOND.into(), f.loose(SECOND, "second"));
    let out = |_: &str| {};
    let inst = |at: &str, keep: u64| Installer {
        volume: |p| {
            Some(Volume {
                id: p.ends_with("profile").to_string(),
                name: "C:".into(),
            })
        },
        free_space: |_| Some(5 << 30),
        keep_free: Some((f.root.join(at), keep)),
        ..installer(&f, &game, &out)
    };
    assert!(matches!(
        inst("game", 5 << 30).apply(&plan).unwrap_err(),
        Error::NoRoomToStart { .. }
    ));
    inst("profile", 5 << 30).apply(&plan).unwrap();
}

#[test]
fn the_missing_room_to_start_is_rounded_up_and_what_is_left_down() {
    let mb = |n: u64| n << 20;
    let said = Error::NoRoomToStart {
        drive: "C:".into(),
        left: mb(2047),
        short: mb(1),
    };
    assert_eq!(
        said.to_string(),
        "Free up at least 0.1 GB on C: to start F1 25. It needs 2.0 GB free there and would find 1.9 GB"
    );
}

#[test]
fn launcher_caches_on_the_game_drive_are_linked_and_addon_files_go_through_the_link_cache() {
    let data = Path::new("/data");
    let root = crate::store::linkable_root(data);
    let placed =
        data.join("cache/maps/track/abc/2025_asset_groups/environment_package/tracks/track/track.erp");
    let overlay = data.join("cache/overlay/default/0123/game_package/x.bin");
    let addon = data.join("addons/some.addon/track/mipmaps/a.mipmaps");
    assert!(!crate::install::copy::through_cache(Some(false), &root, &placed));
    assert!(!crate::install::copy::through_cache(Some(false), &root, &overlay));
    assert!(crate::install::copy::through_cache(Some(false), &root, &addon));
    assert!(crate::install::copy::through_cache(Some(true), &root, &placed));
    assert!(crate::install::copy::through_cache(None, &root, &addon));
}

#[test]
fn only_the_launchers_own_folder_holds_no_originals() {
    for rel in [
        CONFIG,
        "Swofty/a",
        "SWOFTY\\addons\\a.b\\config.json",
        "./swofty//a",
        LOADER_DIR,
    ] {
        assert!(in_loader_dir(rel), "{rel}");
    }
    for rel in [
        GVDB,
        "swofty-cache/a",
        "a/swofty/b",
        "swofty/../F1_25.exe",
        "swofty\\..\\F1_25.exe",
        "",
    ] {
        assert!(!in_loader_dir(rel), "{rel}");
    }
}

/// `f`'s plan with `body` put at [`CONFIG`], as an addon's helper that also writes it in the game folder does.
fn helper_plan(f: &Fixture, body: &str) -> Plan {
    let mut plan = f.plan();
    plan.added.insert(CONFIG.into(), f.loose(CONFIG, body));
    put(&f.game.join(CONFIG), body);
    plan
}

#[test]
fn a_file_an_addons_helper_writes_in_swofty_never_stops_play() {
    let f = Fixture::new("helper-writes");
    let game = f.game();
    let inst = installer(&f, &game, &quiet);
    for body in ["one", "two", "two"] {
        inst.apply(&helper_plan(&f, body)).unwrap();
        assert_eq!(f.read(CONFIG).as_deref(), Some(body));
        assert!(inst.baseline().unwrap().files.is_empty());
        inst.roll_back(false).unwrap();
        assert_eq!(f.read(CONFIG), None);
    }

    put(&f.game.join(FIRST), "first");
    let mut plan = f.plan();
    plan.added.insert(FIRST.into(), f.built(FIRST, "first"));
    let Err(Error::Leftovers(found)) = inst.apply(&plan) else {
        panic!("the same bytes anywhere else are a leftover");
    };
    assert!(found.len() == 1 && found[0].owned, "{found:?}");
}

#[test]
fn a_helpers_file_recorded_as_an_original_heals_on_the_next_play() {
    let f = Fixture::new("helper-recorded");
    let game = f.game();
    let inst = installer(&f, &game, &quiet);
    put(&f.game.join(CONFIG), "old");
    let mut recorded = Baseline::new(&game.identity);
    recorded.record(&inst.objects(), &f.game, CONFIG, &()).unwrap();
    recorded.save(&f.data).unwrap();
    let mut placed = Placed::load(&f.data).unwrap();
    placed.insert(CONFIG, sha256_bytes(b"new"), true);
    placed.save(&f.data).unwrap();
    assert!(inst.baseline().unwrap().files.is_empty());
    assert!(!Placed::load(&f.data).unwrap().get(CONFIG).unwrap().replaced);

    // The recorded original is back in the folder.
    let plan = helper_plan(&f, "new");
    put(&f.game.join(CONFIG), "old");
    inst.apply(&plan).unwrap();
    assert_eq!(f.read(CONFIG).as_deref(), Some("new"));
    assert_eq!(aside(&f), ["old"]);
    inst.roll_back(false).unwrap();
    for body in ["new", "newer", "newest"] {
        inst.apply(&helper_plan(&f, body)).unwrap();
        assert_eq!(f.read(CONFIG).as_deref(), Some(body));
        inst.roll_back(false).unwrap();
    }
    assert_eq!(aside(&f), ["old"]);
}

/// What was set aside from [`CONFIG`], in order of its text.
fn aside(f: &Fixture) -> Vec<String> {
    let all = crate::game_folder::recovery::set_aside_dir(&f.data);
    let mut out: Vec<String> = std::fs::read_dir(all)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| std::fs::read_to_string(e.path().join(CONFIG)).ok())
        .collect();
    out.sort();
    out
}

#[test]
fn a_placed_file_changed_while_playing_is_set_aside_and_play_goes_on() {
    let f = Fixture::new("helper-changed");
    let game = f.game();
    let inst = installer(&f, &game, &quiet);
    let mut plan = f.plan();
    plan.added.insert(CONFIG.into(), f.loose(CONFIG, "ours"));
    for changed in ["in game 1", "in game 2", "in game 2"] {
        inst.apply(&plan).unwrap();
        assert_eq!(f.read(CONFIG).as_deref(), Some("ours"));
        // A plugin's save takes the place of the placed file, which may be a link.
        std::fs::remove_file(f.game.join(CONFIG)).unwrap();
        put(&f.game.join(CONFIG), changed);
        inst.roll_back(false).unwrap();
        assert_eq!(f.read(CONFIG).as_deref(), Some(changed), "the rollback leaves it");
    }
    inst.apply(&plan).unwrap();
    assert_eq!(aside(&f), ["in game 1", "in game 2"]);

    // A plan another file stops changes nothing.
    inst.roll_back(false).unwrap();
    put(&f.game.join(CONFIG), "in game 3");
    put(&f.game.join(FIRST), "the player's");
    plan.added.insert(FIRST.into(), f.built(FIRST, "first"));
    assert!(matches!(inst.apply(&plan), Err(Error::Leftovers(c)) if c.len() == 1 && c[0].path == FIRST));
    assert_eq!(f.read(CONFIG).as_deref(), Some("in game 3"));
}

#[test]
fn a_restore_keeps_a_changed_file_of_an_addon() {
    let f = Fixture::new("helper-restore");
    let game = f.game();
    let inst = installer(&f, &game, &quiet);
    put(&f.game.join(CONFIG), "changed");
    let mut recorded = Baseline::new(&game.identity);
    recorded.record(&inst.objects(), &f.game, CONFIG, &()).unwrap();
    recorded.save(&f.data).unwrap();
    put(&f.game.join(CONFIG), "the player's");
    inst.restore_setting_aside().unwrap();
    assert_eq!(f.read(CONFIG), None);
    let kept = crate::addons::storage::unrecorded_dir(&f.data).join(CONFIG);
    assert_eq!(std::fs::read_to_string(kept).unwrap(), "the player's");
}

#[test]
fn an_install_whose_journal_cannot_be_written_changes_no_game_file() {
    let f = Fixture::new("no-journal");
    let game = f.game();
    let mut plan = f.plan();
    plan.data.insert(GVDB.into(), f.built(GVDB, "db-mod"));
    put(&f.data.join("state/journal"), "not a folder");
    let original = f.snapshot();
    let quiet = |_: &str| {};
    assert!(installer(&f, &game, &quiet).apply(&plan).is_err());
    assert_eq!(f.snapshot(), original);
}

#[test]
fn a_sessions_journal_holds_the_versions_its_build_was_made_with() {
    let f = Fixture::new("journal-versions");
    for id in ["x.on", "x.off"] {
        let manifest = format!(
            r#"{{ "schema_version": 1, "id": "{id}", "name": "{id}", "version": "1.2.0", "author": "a",
                 "compat": {{ "game": "f1_25" }} }}"#
        );
        put(&f.data.join("addons").join(id).join("swofty.json"), &manifest);
    }
    put(
        &f.data.join("profiles/MODDED.json"),
        r#"{"schema_version":1,"name":"MODDED","addons":[{"id":"x.on","enabled":true},{"id":"x.off","enabled":false}]}"#,
    );
    let game = f.game();
    let mut plan = f.plan();
    plan.data.insert(GVDB.into(), f.built(GVDB, "db-modded"));
    let quiet = |_: &str| {};
    let inst = Installer {
        session: true,
        ..installer(&f, &game, &quiet)
    };
    inst.apply(&plan).unwrap();
    let open = Journal::open(&f.data).unwrap();
    assert_eq!(open[0].addons.get("x.on").map(String::as_str), Some("1.2.0"));
    assert_eq!(open[0].addons.get("x.off"), None);
    assert!(open[0].created_ms().is_some());
}
