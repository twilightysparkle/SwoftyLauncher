use swofty_formats::gvdb::Record;
use swofty_formats::hash::fnv1a64;

use super::*;
use crate::addons::builtin::CORE_ID;

const COUNT: &str = "l.list_0._entrant_instancecount_";

fn pool() -> Gvdb {
    let mut records = vec![
        Record::new("l._list_instancecount_", 0, "1"),
        Record::new("l.list_0._metadata_", 4, "pool"),
        Record::new(COUNT, 0, "3"),
    ];
    for (i, label) in ["senna", "tsolov", "rasmussen"].into_iter().enumerate() {
        records.push(Record::new(&format!("l.list_0.entrant_{i}._metadata_"), 4, label));
    }
    Gvdb::new(records)
}

fn add_entrant(label: &str) -> String {
    format!(
        r#"{{"op":"db.add-row","table":"l.list[_metadata_=pool]","from":"l.list[_metadata_=pool].entrant[_metadata_=senna]","set":{{"_metadata_":"{label}"}}}}"#
    )
}

fn set_count(n: usize) -> String {
    format!(
        r#"{{"op":"db.set","select":"l.list[_metadata_=pool]","field":"_entrant_instancecount_","value":"{n}"}}"#
    )
}

fn build(ops: &[(&str, String)]) -> (Gvdb, Vec<String>, Planned) {
    let features = Features::default();
    let opt_in = BTreeSet::new();
    let names = BTreeMap::from([("adder".to_owned(), "More Drivers".to_owned())]);
    let mut p = Planner::new(&features, &opt_in).names(names);
    for (addon, json) in ops {
        p.add_fields(
            addon,
            BTreeMap::from([("l.list_0.entrant".to_owned(), vec!["_metadata_".to_owned()])]),
        );
        p.push(op(addon, json));
    }
    let mut db = pool();
    let stock = db.records.iter().map(|r| r.key).collect();
    let mut report = DbReport::default();
    p.apply_db_report(&mut db, &stock, &HashSet::new(), &mut report)
        .unwrap();
    let warnings = report
        .warnings
        .into_iter()
        .filter(|w| w.contains("row count hides"))
        .collect();
    (db, warnings, p.finish())
}

fn added(addon: &str, labels: &[&str]) -> Vec<(&'static str, String)> {
    let addon = match addon {
        "adder" => "adder",
        _ => "other",
    };
    labels.iter().map(|l| (addon, add_entrant(l))).collect()
}

#[test]
fn a_count_an_addon_sets_after_another_added_rows_warns_and_changes_nothing() {
    let mut ops = added("adder", &["kubica", "lorandi"]);
    ops.push(("cutter", set_count(2)));
    let (db, warnings, planned) = build(&ops);
    assert_eq!(db.get_text(COUNT).as_deref(), Some("2"));
    assert_eq!(
        db.get_text("l.list_0.entrant_4._metadata_").as_deref(),
        Some("lorandi")
    );
    assert_eq!(
        warnings,
        [
            "cutter: its row count hides 2 row(s) that More Drivers added to l.list_0.entrant (pool): the count is 2, and the game reads no row past it. Turn one of the two off, or move cutter above More Drivers"
        ]
    );
    assert_eq!(planned.conflicts.len(), 1);
    assert_eq!(planned.conflicts[0].target, Target::Record(fnv1a64(COUNT)));
    assert_eq!(planned.conflicts[0].winner, origin("cutter"));
    assert_eq!(planned.conflicts[0].overridden, [origin("adder")]);
    assert_eq!(
        planned.record_names.get(&fnv1a64(COUNT)).map(String::as_str),
        Some("l.list[_metadata_=pool]._entrant_instancecount_")
    );
}

#[test]
fn rows_added_after_the_count_was_set_show_and_give_no_warning() {
    let mut ops = vec![("cutter", set_count(2))];
    ops.extend(added("adder", &["kubica", "lorandi"]));
    let (db, warnings, planned) = build(&ops);
    assert_eq!(db.get_text(COUNT).as_deref(), Some("4"));
    assert!(warnings.is_empty(), "{warnings:?}");
    assert!(planned.conflicts.is_empty());
}

#[test]
fn an_addon_that_shortens_the_games_rows_or_its_own_gives_no_warning() {
    let (_, warnings, planned) = build(&[("cutter", set_count(2))]);
    assert!(warnings.is_empty(), "{warnings:?}");
    assert!(planned.conflicts.is_empty());
    let mut ops = added("adder", &["kubica", "lorandi"]);
    ops.push(("adder", set_count(4)));
    let (db, warnings, planned) = build(&ops);
    assert_eq!(db.get_text(COUNT).as_deref(), Some("4"));
    assert!(warnings.is_empty(), "{warnings:?}");
    assert!(planned.conflicts.is_empty());
}

#[test]
fn a_count_past_the_last_added_row_gives_no_warning_and_one_between_counts_the_hidden_ones() {
    let mut ops = added("adder", &["kubica", "lorandi"]);
    ops.push(("cutter", set_count(5)));
    assert!(build(&ops).1.is_empty());
    let mut ops = added("adder", &["kubica", "lorandi"]);
    ops.push(("cutter", set_count(4)));
    let (_, warnings, _) = build(&ops);
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("hides 1 row(s)"), "{warnings:?}");
}

#[test]
fn each_addon_whose_rows_are_hidden_gets_its_own_warning_from_the_addon_that_hid_them() {
    let mut ops = added("adder", &["kubica"]);
    ops.extend(added("other", &["lorandi", "maini"]));
    ops.push(("cutter", set_count(3)));
    ops.push(("last", set_count(2)));
    let (_, warnings, planned) = build(&ops);
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert!(warnings.iter().all(|w| w.starts_with("cutter: ")), "{warnings:?}");
    assert!(warnings.iter().any(|w| w.contains("1 row(s) that More Drivers")));
    assert!(warnings.iter().any(|w| w.contains("2 row(s) that other")));
    assert_eq!(planned.conflicts.len(), 1);
    assert_eq!(planned.conflicts[0].winner, origin("last"));
    let mut lost = planned.conflicts[0].overridden.clone();
    lost.sort_by(|a, b| a.addon.cmp(&b.addon));
    assert_eq!(lost, ["adder", "cutter", "other"].map(origin));
}

#[test]
fn a_pair_with_the_core_gets_the_warning_without_advice_the_player_cannot_follow() {
    for (adder, cutter) in [(CORE_ID, "season"), ("season", CORE_ID)] {
        let (_, warnings, planned) = build(&[(adder, add_entrant("kubica")), (cutter, set_count(3))]);
        assert_eq!(
            warnings,
            [format!(
                "{cutter}: its row count hides 1 row(s) that {adder} added to l.list_0.entrant (pool): the count is 3, and the game reads no row past it"
            )]
        );
        assert_eq!(planned.conflicts.len(), 1);
    }
}
