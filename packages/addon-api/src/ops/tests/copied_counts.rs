//! Extra Teams 2026 adds a team to the tables of the 2026 career, and F1 1990 copies those tables with a
//! fields list that names the game's own rows, then adds its own teams.

use std::collections::BTreeMap;

use swofty_formats::gvdb::{Gvdb, Record};

use super::*;
use crate::ops::apply::add_row::counts::KEEP_COUNTS;
use crate::ops::*;

const COUNT: &str = "teams._team_instancecount_";

fn career() -> Gvdb {
    let mut records = vec![
        Record::new("points._group_instancecount_", 0, "1"),
        Record::new("points.group_0._metadata_", 4, "career_2026"),
        Record::new("points.group_0.teams._team_instancecount_", 0, "2"),
    ];
    for (i, team) in ["ferrari_26", "haas_26"].iter().enumerate() {
        let row = format!("points.group_0.teams.team_{i}");
        records.push(Record::new(&format!("{row}._metadata_"), 4, *team));
        records.push(Record::new(&format!("{row}.linked"), 4, *team));
    }
    Gvdb::new(records)
}

/// The key catalogue knows the group and not the teams in it, as for `resource_points.data_group_N`.
fn names() -> Catalogue {
    let mut names = catalogue(&[]);
    names
        .shapes
        .insert("points.group_N".to_owned(), vec!["_metadata_".to_owned()]);
    names
}

fn extra_team() -> DbOps {
    ops(r#"{"schema_version":1,
        "fields":{"points.group_0.teams.team":["_metadata_","linked"]},
        "ops":[{"op":"add-row","table":"points.group_0.teams","from":"points.group_0.teams.team_1",
          "set":{"_metadata_":"extra","linked":"extra_26"}}]}"#)
}

const GROUP_FIELDS: &str = r#""points.group":["_metadata_","teams._team_instancecount_",
    "teams.team_0._metadata_","teams.team_0.linked","teams.team_1._metadata_","teams.team_1.linked"],
    "points.group[_metadata_=career_1990].teams.team":["_metadata_","linked"]"#;

fn copy_group(set: &str, then: &str) -> DbOps {
    ops(&format!(
        r#"{{"schema_version":1,"fields":{{{GROUP_FIELDS}}},"ops":[
            {{"op":"add-row","table":"points","from":"points.group[_metadata_=career_2026]",
              "set":{{"_metadata_":"career_1990"{set}}}}}{then}]}}"#
    ))
}

const OWN_TEAM: &str = r#",{"op":"add-row","table":"points.group[_metadata_=career_1990].teams",
    "from":"points.group[_metadata_=career_1990].teams.team[linked=haas_26]",
    "set":{"_metadata_":"larrousse","linked":"larrousse_1990"}}"#;

fn build(files: &[DbOps]) -> (Gvdb, Vec<String>) {
    let mut db = career();
    let mut report = DbReport::default();
    for file in files {
        apply_db_ops_report(&mut db, file, &names(), &mut report).unwrap();
    }
    let lowered = report.lines.into_iter();
    let lowered = lowered.filter(|l| l.contains("were not copied")).collect();
    (db, lowered)
}

fn linked(db: &Gvdb, group: usize) -> Vec<Option<String>> {
    let teams = format!("points.group_{group}.teams");
    let count = db.instance_count(&teams, "team").unwrap();
    (0..count)
        .map(|i| db.get_text(&format!("{teams}.team_{i}.linked")))
        .collect()
}

fn teams(names: &[&str]) -> Vec<Option<String>> {
    names.iter().map(|n| Some(n.to_string())).collect()
}

#[test]
fn a_copied_table_counts_only_the_rows_that_were_copied() {
    let (db, lowered) = build(&[extra_team(), copy_group("", OWN_TEAM)]);
    assert_eq!(linked(&db, 0), teams(&["ferrari_26", "haas_26", "extra_26"]));
    assert_eq!(
        linked(&db, 1),
        teams(&["ferrari_26", "haas_26", "larrousse_1990"])
    );
    assert_eq!(lowered.len(), 1, "{lowered:?}");
    assert!(
        lowered[0].starts_with("add-row points.group_1 (from points.group[_metadata_=career_2026]): ")
            && lowered[0].contains("teams._team_instancecount_ is 2, not the source's 3"),
        "{lowered:?}"
    );
}

#[test]
fn a_team_added_after_the_copy_leaves_the_copy_alone() {
    let (db, lowered) = build(&[copy_group("", OWN_TEAM), extra_team()]);
    assert_eq!(linked(&db, 0), teams(&["ferrari_26", "haas_26", "extra_26"]));
    assert_eq!(
        linked(&db, 1),
        teams(&["ferrari_26", "haas_26", "larrousse_1990"])
    );
    assert!(lowered.is_empty(), "{lowered:?}");
}

#[test]
fn the_switch_keeps_the_count_as_copied() {
    KEEP_COUNTS.with(|k| k.set(true));
    let (db, lowered) = build(&[extra_team(), copy_group("", OWN_TEAM)]);
    KEEP_COUNTS.with(|k| k.set(false));
    let mut empty_row = teams(&["ferrari_26", "haas_26", "larrousse_1990"]);
    empty_row.insert(2, None);
    assert_eq!(linked(&db, 1), empty_row);
    assert!(lowered.is_empty(), "{lowered:?}");
}

#[test]
fn a_row_the_same_file_writes_after_the_copy_counts_again() {
    let fill = r#",{"op":"set","select":"points.group_1.teams.team_2","field":"_metadata_",
          "value":"filled","create":true,"type":4},
        {"op":"set","select":"points.group_1.teams.team[_metadata_=filled]","field":"linked",
          "value":"filled_1990","create":true,"type":4}"#;
    let (db, lowered) = build(&[extra_team(), copy_group("", fill)]);
    assert_eq!(linked(&db, 1), teams(&["ferrari_26", "haas_26", "filled_1990"]));
    assert_eq!(lowered.len(), 1, "{lowered:?}");
}

#[test]
fn a_count_the_addon_sets_stays() {
    let set = format!(r#","{COUNT}":"3""#);
    let (db, lowered) = build(&[extra_team(), copy_group(&set, "")]);
    assert_eq!(db.instance_count("points.group_1.teams", "team"), Some(3));
    assert!(lowered.is_empty(), "{lowered:?}");

    let later = format!(
        r#",{{"op":"set","select":"points.group_1","field":"{COUNT}","value":"1"}},
        {{"op":"set","select":"points.group_1.teams.team_2","field":"_metadata_","value":"late",
          "create":true,"type":4}}"#
    );
    let (db, _) = build(&[extra_team(), copy_group("", &later)]);
    assert_eq!(db.instance_count("points.group_1.teams", "team"), Some(1));
}

#[test]
fn a_catalogued_table_copies_the_added_row_and_its_count() {
    let mut names = names();
    let shape = |keys: &[&str]| keys.iter().map(|k| k.to_string()).collect::<Vec<_>>();
    names
        .shapes
        .insert("points.group_N".to_owned(), shape(&["_metadata_", "+teams.team"]));
    names.shapes.insert(
        "points.group_N.teams.team_N".to_owned(),
        shape(&["_metadata_", "linked"]),
    );
    let mut db = career();
    let mut report = DbReport::default();
    for file in [extra_team(), copy_group("", "")] {
        apply_db_ops_report(&mut db, &file, &names, &mut report).unwrap();
    }
    assert_eq!(linked(&db, 1), teams(&["ferrari_26", "haas_26", "extra_26"]));
    assert!(
        !report.lines.iter().any(|l| l.contains("were not copied")),
        "{:?}",
        report.lines
    );
}

#[test]
fn a_count_above_the_rows_the_source_holds_is_copied_as_it_is() {
    let mut db = career();
    db.records
        .push(Record::new("points.group_0._pool_instancecount_", 0, "4"));
    let file = ops(
        r#"{"schema_version":1,"fields":{"points.group":["_metadata_","_pool_instancecount_"]},"ops":[
            {"op":"add-row","table":"points","from":"points.group_0","set":{"_metadata_":"copy"}}]}"#,
    );
    apply_db_ops(&mut db, &file, &BTreeMap::new()).unwrap();
    assert_eq!(db.instance_count("points.group_1", "pool"), Some(4));
}
