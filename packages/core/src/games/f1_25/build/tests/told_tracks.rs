use std::sync::Mutex;

use swofty_formats::gvdb::Record;

use super::tracks::record_track_game;
use super::*;

const EVENT: &str = "schedule.all_track_events.fixed_event";

/// The passes of the builds this thread ran, and the added tracks they built.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Work {
    pub passes: usize,
    pub placed: usize,
}

thread_local! {
    static WORK: std::cell::Cell<Work> = const { std::cell::Cell::new(Work { passes: 0, placed: 0 }) };
}

pub(crate) fn count(add: impl FnOnce(&mut Work)) {
    let mut work = WORK.get();
    add(&mut work);
    WORK.set(work);
}

/// What a test's build hook does with the tracks `profile_tracks` gives it.
#[derive(Clone, Default)]
struct Ways {
    /// Asks for them, and makes a row of each added one.
    asks: bool,
    /// Adds an event of this name at a stock track, whatever it is told.
    event: Option<String>,
    /// Adds an event at a stock track, named by how many it was told of, so each answer makes another list.
    restless: bool,
    /// Writes the added tracks to a file one op names, and makes no row of them.
    writes: bool,
}

struct Calendar {
    manifest: AddonManifest,
    ways: Arc<Mutex<Ways>>,
    told: Arc<Mutex<Vec<Vec<String>>>>,
}

fn event_row(name: String) -> serde_json::Value {
    serde_json::json!({ "op": "db.add-row", "table": "schedule.all_track_events",
        "from": format!("{EVENT}[_metadata_=rw_melbourne]"), "set": { "_metadata_": name } })
}

impl Addon for Calendar {
    fn manifest(&self) -> &AddonManifest {
        &self.manifest
    }

    fn build(&self, cx: &BuildCx) -> swofty_addon::Result<AssetBatch> {
        let ways = self.ways.lock().unwrap().clone();
        let tracks = match ways.asks {
            true => {
                let game = cx.cx.game.expect("a game");
                game.profile_tracks(&cx.cx.profile.name)?.expect("tracks").tracks
            }
            false => Vec::new(),
        };
        let added: Vec<String> = tracks
            .iter()
            .filter(|t| t.modded)
            .map(|t| t.code.clone())
            .collect();
        self.told.lock().unwrap().push(added.clone());
        let mut ops: Vec<serde_json::Value> = Vec::new();
        if ways.writes {
            std::fs::write(cx.cx.cache_dir.join("rounds.json"), added.join(",")).unwrap();
            ops.push(
                serde_json::json!({ "op": "file.put", "target": "swofty/rounds.json",
                "source": { "root": "cache", "path": "rounds.json" } }),
            );
        } else {
            ops.extend(added.iter().map(|code| {
                serde_json::json!({ "op": "db.add-row", "table": "entrants.teams",
                    "from": "entrants.teams.team[_metadata_=mclaren_26]",
                    "set": { "_metadata_": format!("round_{code}") } })
            }));
        }
        ops.extend(ways.event.map(event_row));
        if ways.restless {
            let events: usize = tracks.iter().map(|t| t.events.len()).sum();
            ops.push(event_row(format!("rw_extra_{events}")));
        }
        let reply: swofty_addon::helper::Built = serde_json::from_value(serde_json::json!({
            "ops": ops,
            "fields": { "entrants.teams.team": ["_metadata_", "stat_id"],
                        EVENT: ["_metadata_", "activity", "stat_id"] },
        }))
        .expect("valid reply");
        let origin = Origin {
            addon: cx.cx.addon.into(),
            item: None,
        };
        Ok(AssetBatch {
            ops: reply
                .ops
                .into_iter()
                .map(|op| Op {
                    op,
                    origin: origin.clone(),
                })
                .collect(),
            fields: reply.fields,
            ..AssetBatch::default()
        })
    }
}

struct Fixture {
    root: PathBuf,
    store: Store,
    game: Game,
    ways: Arc<Mutex<Ways>>,
    told: Arc<Mutex<Vec<Vec<String>>>>,
    /// The calls of a second addon's hook, which asks for nothing.
    quiet: Arc<Mutex<Vec<Vec<String>>>>,
}

impl Fixture {
    fn new(name: &str, ways: Ways) -> Self {
        let root = std::env::temp_dir().join(format!("swofty-told-tracks-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        let game = record_track_game(&root);
        let path = game.dir.join(GVDB);
        let mut records = Gvdb::parse(&std::fs::read(&path).unwrap())
            .unwrap()
            .records
            .to_vec();
        records.extend([
            Record::new("entrants.teams._team_instancecount_", 0, "1"),
            Record::new("entrants.teams.team_0._metadata_", 4, "mclaren_26"),
            Record::new("entrants.teams.team_0.stat_id", 0, "100"),
            Record::new(
                "schedule.activities._activity_race_weekend_instancecount_",
                0,
                "1",
            ),
            Record::new(
                "schedule.activities.activity_race_weekend_0._metadata_",
                4,
                "melbourne",
            ),
            Record::new(
                "schedule.activities.activity_race_weekend_0.track",
                4,
                "melbourne",
            ),
            Record::new("schedule.all_track_events._fixed_event_instancecount_", 0, "1"),
            Record::new(&format!("{EVENT}_0._metadata_"), 4, "rw_melbourne"),
            Record::new(&format!("{EVENT}_0.activity"), 4, "melbourne"),
            Record::new(&format!("{EVENT}_0.stat_id"), 0, "300"),
        ]);
        std::fs::write(&path, Gvdb::new(records).to_bytes()).unwrap();
        let game = Game {
            identity: Identity::detect(&game.dir, Some(1)).unwrap(),
            ..game
        };
        let (ways, told, quiet) = (Arc::new(Mutex::new(ways)), Arc::default(), Arc::default());
        let builtin = |id: &str, ways: &Arc<Mutex<Ways>>, told: &Arc<Mutex<Vec<Vec<String>>>>| {
            Builtin {
            addon: Arc::new(Calendar {
                manifest: AddonManifest::parse(&format!(
                    r#"{{ "schema_version": 1, "id": "{id}", "name": "{id}", "version": "1.0.0", "author": "t",
                         "compat": {{ "game": "f1_25" }} }}"#
                ))
                .unwrap(),
                ways: Arc::clone(ways),
                told: Arc::clone(told),
            }),
            locked: false,
            default_on: true,
        }
        };
        let store = Store::new(root.join("data")).with_builtins(vec![
            builtin("t.calendar", &ways, &told),
            builtin("t.quiet", &Arc::default(), &quiet),
        ]);
        WORK.set(Work::default());
        Self {
            root,
            store,
            game,
            ways,
            told,
            quiet,
        }
    }

    fn change(&self, change: impl FnOnce(&mut Ways)) {
        change(&mut self.ways.lock().unwrap());
    }

    /// The passes and tracks built since the last look.
    fn work(&self) -> (usize, usize) {
        let work = WORK.take();
        (work.passes, work.placed)
    }

    /// How often the hook that asks for nothing was called since the last look.
    fn quiet(&self) -> usize {
        std::mem::take(&mut *self.quiet.lock().unwrap()).len()
    }

    fn add_track(&self) {
        let src = self.root.join("src/mod.okayama");
        std::fs::create_dir_all(src.join("track")).unwrap();
        let files = [
            (
                "swofty.json",
                r#"{ "schema_version": 1, "id": "mod.okayama", "name": "Okayama", "version": "1.0.0",
                     "author": "t", "compat": { "game": "f1_25" }, "operations": { "assets": ["ops.json"] } }"#,
            ),
            (
                "ops.json",
                r#"{ "schema_version": 1, "ops": [{"op":"track.add","source":"track"}] }"#,
            ),
            (
                "track/manifest.json",
                r#"{ "track_code": "okayama", "track_name": "Okayama", "erp": "okayama.erp",
                     "activation": { "copy_from_track": "melbourne", "copy_slot": "melbourne" } }"#,
            ),
        ];
        for (rel, text) in files {
            std::fs::write(src.join(rel), text).unwrap();
        }
        let world = "eaid://environment_package/tracks/okayama/wep/okayama_common.wep";
        std::fs::write(src.join("track/okayama.erp"), archive_of("WEP", &[world], 0)).unwrap();
        self.store.install_addon(&src).unwrap();
        self.turn_track(true);
    }

    fn turn_track(&self, on: bool) {
        self.store
            .update_profile("default", |p| p.set_enabled("mod.okayama", on))
            .unwrap();
    }

    fn build(&self) -> Built {
        build(&self.store, "default", &self.game).unwrap()
    }

    /// The added tracks each call of the hook was told since the last look.
    fn told(&self) -> Vec<Vec<String>> {
        std::mem::take(&mut *self.told.lock().unwrap())
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.root).ok();
    }
}

fn labels(built: &Built, table: &str) -> Vec<String> {
    let db = Gvdb::parse(&std::fs::read(&built.plan.data[GVDB]).unwrap()).unwrap();
    (0..8)
        .filter_map(|i| db.get_text(&format!("{table}_{i}._metadata_")))
        .collect()
}

fn reused(built: &Built) -> bool {
    built.lines.iter().any(|l| l.contains("reusing it"))
}

fn asking() -> Ways {
    Ways {
        asks: true,
        ..Ways::default()
    }
}

#[test]
fn a_new_profile_s_first_build_tells_its_hooks_of_its_tracks_and_equals_the_second() {
    if loader_dir().is_some() {
        return;
    }
    let f = Fixture::new("first", asking());
    f.add_track();
    let first = f.build();
    let okayama = vec!["okayama".to_owned()];
    assert_eq!(f.told(), [Vec::new(), okayama.clone()]);
    assert_eq!(
        f.quiet(),
        1,
        "a hook that wasn't told of tracks isn't called again"
    );
    assert_eq!(f.work(), (2, 1), "only the second pass builds the track");
    let rounds = ["mclaren_26", "round_okayama"];
    assert_eq!(
        labels(&first, "entrants.teams.team"),
        rounds,
        "nothing is applied twice"
    );
    assert_eq!(labels(&first, "tracks.Track"), ["melbourne", "sochi", "okayama"]);
    let database = std::fs::read(&first.plan.data[GVDB]).unwrap();

    let second = f.build();
    assert_eq!(f.told(), std::slice::from_ref(&okayama));
    assert_eq!((f.work(), f.quiet()), ((1, 0), 1));
    assert_eq!(second.buildhash, first.buildhash);
    assert!(reused(&second));

    std::fs::remove_file(second.overlay.join(SAVED_FILE)).unwrap();
    let rebuilt = f.build();
    assert_eq!(
        f.told(),
        [okayama],
        "a build with the last one's tracks asks once"
    );
    assert_eq!(f.work(), (1, 1));
    assert_eq!(std::fs::read(&rebuilt.plan.data[GVDB]).unwrap(), database);
}

#[test]
fn a_removed_track_is_not_told_to_the_hooks_of_the_build_without_it() {
    if loader_dir().is_some() {
        return;
    }
    let f = Fixture::new("removed", asking());
    f.add_track();
    f.build();
    f.told();
    f.work();
    f.turn_track(false);
    let without = f.build();
    assert_eq!(f.told(), [vec!["okayama".to_owned()], Vec::new()]);
    assert_eq!(f.work(), (2, 0));
    let again = f.build();
    assert_eq!(f.told(), [Vec::<String>::new()]);
    assert_eq!(f.work(), (1, 0));
    assert_eq!(again.buildhash, without.buildhash);
    let rows = without
        .plan
        .data
        .get(GVDB)
        .map(|_| labels(&without, "entrants.teams.team"));
    assert!(rows.is_none_or(|r| r == ["mclaren_26"]));
}

#[test]
fn a_build_without_added_tracks_or_whose_hooks_never_ask_runs_them_once() {
    if loader_dir().is_some() {
        return;
    }
    let f = Fixture::new("none", asking());
    f.build();
    assert_eq!((f.told().len(), f.work()), (1, (1, 0)));
    let f = Fixture::new("unasked", Ways::default());
    f.add_track();
    f.build();
    assert_eq!((f.told().len(), f.work()), (1, (1, 1)));
}

#[test]
fn a_changed_option_that_leaves_the_reply_as_it_is_starts_no_second_pass() {
    if loader_dir().is_some() {
        return;
    }
    let f = Fixture::new("option", asking());
    f.add_track();
    f.build();
    f.told();
    f.quiet();
    f.work();
    for name in ["rw_season_1998", "rw_season_2004"] {
        f.change(|ways| ways.event = Some(name.into()));
        let built = f.build();
        assert_eq!(
            f.told().len(),
            2,
            "the events changed, so the hook is asked again"
        );
        assert_eq!((f.work(), f.quiet()), ((1, 1), 1));
        assert_eq!(labels(&built, EVENT), ["rw_melbourne", name]);
        assert_eq!(
            labels(&built, "entrants.teams.team"),
            ["mclaren_26", "round_okayama"]
        );
        let next = f.build();
        assert_eq!((f.told().len(), f.work(), f.quiet()), (1, (1, 0), 1));
        assert_eq!(next.buildhash, built.buildhash);
        assert!(reused(&next));
    }
}

#[test]
fn a_hook_that_only_rewrites_a_file_for_the_new_tracks_starts_a_second_pass() {
    if loader_dir().is_some() {
        return;
    }
    let f = Fixture::new(
        "file",
        Ways {
            writes: true,
            ..asking()
        },
    );
    f.add_track();
    let built = f.build();
    assert_eq!((f.told().len(), f.work()), (2, (2, 1)));
    let next = f.build();
    assert_eq!((f.told().len(), f.work()), (1, (1, 0)));
    assert_eq!(next.buildhash, built.buildhash);
}

#[test]
fn a_hook_whose_answer_changes_the_tracks_every_time_runs_twice_and_the_build_says_so() {
    if loader_dir().is_some() {
        return;
    }
    let f = Fixture::new(
        "restless",
        Ways {
            restless: true,
            ..asking()
        },
    );
    let built = f.build();
    assert_eq!((f.told().len(), f.work(), f.quiet()), (2, (2, 0), 1));
    assert_eq!(labels(&built, EVENT), ["rw_melbourne", "rw_extra_2"]);
    let said = built
        .lines
        .iter()
        .filter(|l| l.starts_with("hooks: the build's tracks changed again"));
    assert_eq!(said.count(), 1, "{:?}", built.lines);
}

#[cfg(unix)]
#[test]
fn a_helper_program_is_asked_again_for_the_build_s_tracks_and_its_reply_is_built() {
    use std::io::Write;
    if loader_dir().is_some() {
        return;
    }
    let f = Fixture::new("helper", Ways::default());
    f.add_track();
    let src = f.root.join("src/t.helper");
    std::fs::create_dir_all(src.join("bin")).unwrap();
    std::fs::write(
        src.join("swofty.json"),
        r#"{ "schema_version": 1, "id": "t.helper", "name": "Helper", "version": "1.0.0", "author": "t",
             "compat": { "game": "f1_25" },
             "launcher": { "program": { "linux": "bin/helper", "macos": "bin/helper" },
                           "sections": [{ "id": "items", "title": "Items", "icon": "package" }], "build": true } }"#,
    )
    .unwrap();
    std::fs::write(src.join("bin/helper"), "").unwrap();
    f.store.install_addon(&src).unwrap();
    f.store
        .update_profile("default", |p| p.set_enabled("t.helper", true))
        .unwrap();
    let calls = f.root.join("calls");
    let script = format!(
        r#"#!/bin/sh
n=0
read -r l; echo '{{"id":0,"result":{{"api":1}}}}'
while read -r l; do
  case "$l" in *'"method":"build"'*) ;; *) continue ;; esac
  n=$((n+1))
  echo '{{"id":9,"method":"profile_tracks","params":null}}'
  read -r a
  case "$a" in *okayama*) round=round_okayama ;; *) round=round_none ;; esac
  echo "$round" >> '{}'
  echo '{{"id":'$n',"result":{{"ops":[{{"op":"db.add-row","table":"entrants.teams","from":"entrants.teams.team[_metadata_=mclaren_26]","set":{{"_metadata_":"'$round'"}}}}],"fields":{{"entrants.teams.team":["_metadata_","stat_id"]}},"lines":["built"]}}}}'
done
"#,
        calls.display()
    );
    let program = f.store.addons_dir().join("t.helper/bin/helper");
    let mut cat = std::process::Command::new("sh")
        .args(["-c", r#"cat > "$0" && chmod 755 "$0""#])
        .arg(&program)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    cat.stdin.take().unwrap().write_all(script.as_bytes()).unwrap();
    assert!(cat.wait().unwrap().success());

    let built = f.build();
    let called = || std::fs::read_to_string(&calls).unwrap();
    assert_eq!(called(), "round_none\nround_okayama\n");
    assert_eq!((f.work(), f.quiet()), ((2, 1), 1));
    assert_eq!(
        labels(&built, "entrants.teams.team"),
        ["mclaren_26", "round_okayama"]
    );
    let next = f.build();
    assert_eq!(called(), "round_none\nround_okayama\nround_okayama\n");
    assert_eq!(f.work(), (1, 0));
    assert_eq!(next.buildhash, built.buildhash);
}
