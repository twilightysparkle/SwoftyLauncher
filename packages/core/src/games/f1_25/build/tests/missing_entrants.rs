use swofty_formats::gvdb::Record;

use super::*;
use crate::profile::conflicts::MissingEntrants;

const LISTS: &str = "entrants.entrant_lists";

/// The stock database: the content set offers `f1`, whose one entry is norris.
fn stock() -> Vec<Record> {
    let entry = format!("{LISTS}.entrant_list_0.entrant_0");
    let row = format!("{LISTS}.entrants.entrant_0");
    [
        ("content_sets._content_set_instancecount_".to_owned(), "1"),
        (
            "content_sets.content_set_0._available_entrant_lists_instancecount_".to_owned(),
            "1",
        ),
        (
            "content_sets.content_set_0.available_entrant_lists_0.entrant_lists".to_owned(),
            "f1",
        ),
        (format!("{LISTS}._entrant_list_instancecount_"), "1"),
        (format!("{LISTS}.entrant_list_0._metadata_"), "f1"),
        (format!("{LISTS}.entrant_list_0._entrant_instancecount_"), "1"),
        (format!("{entry}._metadata_"), "seat"),
        (format!("{entry}.entrant_reference"), "norris"),
        (format!("{LISTS}.entrants._entrant_instancecount_"), "1"),
        (format!("{row}._metadata_"), "norris"),
        (format!("{row}.driver"), "lando_norris"),
    ]
    .into_iter()
    .map(|(path, value)| Record::new(&path, 4, value))
    .collect()
}

struct Lineups {
    root: PathBuf,
    store: Store,
    game: Game,
}

impl Lineups {
    fn new(tag: &str, stock: Vec<Record>) -> Self {
        let root = std::env::temp_dir().join(format!("swofty-missing-{tag}-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        let dir = root.join("game");
        std::fs::create_dir_all(dir.join("game_package/gamedatabases")).unwrap();
        std::fs::write(dir.join(crate::GAME_EXE), "exe").unwrap();
        std::fs::write(dir.join(GVDB), Gvdb::new(stock).to_bytes()).unwrap();
        let game = Game {
            identity: Identity::detect(&dir, Some(1)).unwrap(),
            dir,
            user_reg: None,
        };
        let store = Store::new(root.join("data"));
        Self { root, store, game }
    }

    fn add(&self, id: &str, name: &str, ops: &str) {
        self.add_from(id, name, "", ops);
    }

    fn add_from(&self, id: &str, name: &str, origin: &str, ops: &str) {
        let src = self.root.join("src").join(id);
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(
            src.join("swofty.json"),
            format!(
                r#"{{ "schema_version": 1, "id": "{id}", "name": "{name}", "version": "1.0.0", "author": "t", {origin}
                     "compat": {{ "game": "f1_25" }}, "operations": {{ "database": ["db.json"] }} }}"#
            ),
        )
        .unwrap();
        std::fs::write(
            src.join("db.json"),
            format!(
                r#"{{ "schema_version": 1, "fields": {{ "{LISTS}.entrants.entrant": ["_metadata_", "driver"] }},
                     "ops": [{ops}] }}"#
            ),
        )
        .unwrap();
        self.store.install_addon(&src).unwrap();
        self.store
            .update_profile("default", |p| p.set_enabled(id, true))
            .unwrap();
    }

    fn build(&self) -> Built {
        build(&self.store, "default", &self.game).unwrap()
    }
}

impl Drop for Lineups {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.root).ok();
    }
}

fn names(entrant: &str) -> String {
    format!(
        r#"{{ "op": "set", "select": "{LISTS}.entrant_list[_metadata_=f1].entrant[_metadata_=seat]",
             "field": "entrant_reference", "value": "{entrant}" }}"#
    )
}

fn adds(entrant: &str) -> String {
    format!(
        r#"{{ "op": "add-row", "table": "{LISTS}.entrants", "from": "{LISTS}.entrants.entrant[_metadata_=norris]",
             "set": {{ "_metadata_": "{entrant}" }} }}"#
    )
}

fn renames(from: &str, to: &str) -> String {
    format!(
        r#"{{ "op": "set", "select": "{LISTS}.entrants.entrant[_metadata_={from}]", "field": "_metadata_",
             "value": "{to}" }}"#
    )
}

fn because_of(addon: &str, entrant: &str) -> Vec<MissingEntrants> {
    let name = match addon {
        "t.old" => "Old Pack",
        _ => "Grid",
    };
    vec![MissingEntrants {
        addon: Some(addon.into()),
        name: Some(name.into()),
        lists: ["f1".to_owned()].into(),
        entrants: [entrant.to_owned()].into(),
    }]
}

#[test]
fn a_line_up_that_names_an_entrant_nobody_adds_is_reported_with_its_addon_on_every_build() {
    if loader_dir().is_some() {
        return;
    }
    let l = Lineups::new("nobody", stock());
    l.add("t.grid", "Grid", &names("dm_208"));
    let built = l.build();
    assert_eq!(built.report.missing_entrants, because_of("t.grid", "dm_208"));
    let line = "Grid: the line-up(s) f1 name entrants that no row has: dm_208;";
    assert!(
        built.warnings.iter().any(|w| w.starts_with(line)),
        "{:?}",
        built.warnings
    );
    let again = l.build();
    assert!(again.reused);
    assert_eq!(again.report.missing_entrants, because_of("t.grid", "dm_208"));
    let last = crate::profile::conflicts::last(&l.store, "default").unwrap();
    assert_eq!(last.missing_entrants, because_of("t.grid", "dm_208"));
}

#[test]
fn an_entrant_a_later_addon_adds_raises_no_alarm() {
    if loader_dir().is_some() {
        return;
    }
    let l = Lineups::new("later", stock());
    l.add("t.grid", "Grid", &names("dm_208"));
    l.add("t.drivers", "Drivers", &adds("dm_208"));
    let built = l.build();
    assert_eq!(built.order, [CORE_ID, "t.grid", "t.drivers"]);
    assert_eq!(built.report.missing_entrants, []);
}

#[test]
fn the_addon_that_took_the_row_away_is_named_and_not_the_one_whose_line_up_needs_it() {
    if loader_dir().is_some() {
        return;
    }
    let l = Lineups::new("taken", stock());
    l.add(
        "t.season",
        "Season",
        &format!("{}, {}", adds("dm_208"), names("dm_208")),
    );
    l.add("t.old", "Old Pack", &renames("dm_208", "jarno"));
    assert_eq!(l.build().report.missing_entrants, because_of("t.old", "dm_208"));
}

#[test]
fn the_line_up_written_after_the_row_went_is_the_one_named() {
    if loader_dir().is_some() {
        return;
    }
    let l = Lineups::new("after", stock());
    l.add("t.season", "Season", &adds("dm_208"));
    l.add("t.old", "Old Pack", &renames("dm_208", "jarno"));
    l.add("t.grid", "Grid", &names("dm_208"));
    assert_eq!(l.build().report.missing_entrants, because_of("t.grid", "dm_208"));
}

#[test]
fn an_added_line_up_entry_that_names_nobody_is_its_addons() {
    if loader_dir().is_some() {
        return;
    }
    let l = Lineups::new("entry", stock());
    let entries = format!("{LISTS}.entrant_list_0");
    l.add(
        "t.grid",
        "Grid",
        &format!(
            r#"{{ "op": "add-row", "table": "{entries}", "from": "{entries}.entrant[_metadata_=seat]",
                 "set": {{ "_metadata_": "seat2", "entrant_reference": "dm_208" }} }}"#
        ),
    );
    assert_eq!(l.build().report.missing_entrants, because_of("t.grid", "dm_208"));
}

#[test]
fn a_change_that_waits_for_a_later_addon_is_checked_too() {
    if loader_dir().is_some() {
        return;
    }
    let l = Lineups::new("waits", stock());
    l.add("t.old", "Old Pack", &renames("dm_208", "jarno"));
    l.add(
        "t.season",
        "Season",
        &format!("{}, {}", adds("dm_208"), names("dm_208")),
    );
    let built = l.build();
    assert_eq!(built.order, [CORE_ID, "t.old", "t.season"]);
    assert_eq!(built.report.missing_entrants, because_of("t.old", "dm_208"));
}

#[test]
fn a_row_the_lowered_count_hides_is_missing_because_of_the_addon_that_lowered_it() {
    if loader_dir().is_some() {
        return;
    }
    let mut stock = stock();
    stock.retain(|r| {
        r.key != swofty_formats::hash::fnv1a64(format!("{LISTS}.entrants._entrant_instancecount_"))
    });
    for (path, value) in [
        ("_entrant_instancecount_", "2"),
        ("entrant_1._metadata_", "piastri"),
        ("entrant_1.driver", "oscar_piastri"),
    ] {
        stock.push(Record::new(&format!("{LISTS}.entrants.{path}"), 4, value));
    }
    let l = Lineups::new("count", stock);
    l.add("t.grid", "Grid", &names("piastri"));
    assert_eq!(l.build().report.missing_entrants, []);
    l.add(
        "t.old",
        "Old Pack",
        &format!(r#"{{ "op": "set", "select": "{LISTS}.entrants", "field": "_entrant_instancecount_", "value": "1" }}"#),
    );
    assert_eq!(l.build().report.missing_entrants, because_of("t.old", "piastri"));
}

#[test]
fn an_imported_mod_that_is_left_out_is_not_asked_about_as_well() {
    if loader_dir().is_some() {
        return;
    }
    let l = Lineups::new("left-out", stock());
    l.add_from(
        "t.helmet",
        "Helmet",
        r#""origin": { "tool": "teamsimplified.mods", "file": "Helmet.zip" },"#,
        &renames("norris", "jarno"),
    );
    let built = l.build();
    assert_eq!(built.report.left_out_db.len(), 1);
    assert_eq!(built.report.missing_entrants, []);
}

#[test]
fn an_imported_mod_shortens_the_pool_but_not_the_entrants_table() {
    if loader_dir().is_some() {
        return;
    }
    let mut stock = stock();
    let pool = format!("{LISTS}.entrant_list_0");
    let label = format!("{pool}._metadata_");
    let offered = "content_sets.content_set_0.available_entrant_lists_0.entrant_lists";
    let renamed = [label.as_str(), offered].map(swofty_formats::hash::fnv1a64);
    stock.retain(|r| !renamed.contains(&r.key));
    stock.push(Record::new(&label, 4, "f1_2026_driver_pool"));
    stock.push(Record::new(offered, 4, "f1_2026_driver_pool"));
    let l = Lineups::new("pool", stock);
    let row = |entrant: &str| {
        format!(
            r#"{{ "op": "add-row", "table": "{pool}", "from": "{pool}.entrant[_metadata_=seat]",
                 "set": {{ "_metadata_": "{entrant}", "entrant_reference": "{entrant}" }} }}"#
        )
    };
    let lowers = |table: &str| {
        format!(r#"{{ "op": "set", "select": "{table}", "field": "_entrant_instancecount_", "value": "1" }}"#)
    };
    l.add(
        "t.drivers",
        "Drivers",
        &format!("{}, {}", adds("dm_208"), row("dm_208")),
    );
    l.add_from(
        "t.season",
        "Season",
        r#""origin": { "tool": "teamsimplified.mods", "file": "Season.zip" },"#,
        &format!("{}, {}", lowers(&pool), lowers(&format!("{LISTS}.entrants"))),
    );
    let built = l.build();
    assert_eq!(built.order, [CORE_ID, "t.drivers", "t.season"]);
    assert!(built.report.left_out_db.is_empty());
    assert_eq!(built.report.missing_entrants, []);
    let line = "Season: made for an older version of the game: 1 lower row count(s)";
    assert!(
        built.warnings.iter().any(|w| w.starts_with(line)),
        "{:?}",
        built.warnings
    );
}
