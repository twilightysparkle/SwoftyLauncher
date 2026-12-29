use super::*;
use swofty_formats::gvdb::Record;
use swofty_formats::hash::fnv1a64;

const COUNT: &str = "_TrackDataSet_instancecount_";

// The game's sets, whose second holds a second track.
fn shipped() -> Gvdb {
    let mut db = track_sets();
    let set = format!("{SETS}.TrackDataSet_1");
    db.records
        .push(Record::new(&format!("{set}.TrackData_1._metadata_"), 4, "jeddah"));
    db.set(&format!("{set}._TrackData_instancecount_"), "2", None)
        .unwrap();
    db
}

// The same with a track a mod added to the third set.
fn database() -> Gvdb {
    let mut db = shipped();
    let added = format!("{SETS}.TrackDataSet_2.TrackData_1");
    db.records
        .push(Record::new(&format!("{added}._metadata_"), 4, "added"));
    db.set(
        &format!("{SETS}.TrackDataSet_2._TrackData_instancecount_"),
        "2",
        None,
    )
    .unwrap();
    db
}

fn add_set(label: &str) -> String {
    format!(
        r#"{{"op":"db.add-row","table":"{SETS}","from":"{SETS}.TrackDataSet[_metadata_=f2_2023]","set":{{"_metadata_":"{label}"}}}}"#
    )
}

fn built(ops: &[(&str, String)], imported: &[&str]) -> (Result<Gvdb>, Vec<(String, usize)>) {
    let features = Features::default();
    let none = BTreeSet::new();
    let mut p = Planner::new(&features, &none);
    for (addon, json) in ops {
        p.push(op(addon, json));
    }
    let guarded = imported.iter().map(|s| s.to_string()).collect();
    let count = fnv1a64(format!("{SETS}.{COUNT}"));
    p.keep_counts(guarded, Box::new(move |key| key == count));
    let mut db = database();
    let stock = shipped().records.iter().map(|r| r.key).collect();
    let done = p.apply_db_report(&mut db, &stock, &Default::default(), &mut DbReport::default());
    (done.map(|_| db), p.take_kept_counts().into_iter().collect())
}

fn count(db: &Gvdb) -> Option<String> {
    db.get_text(&format!("{SETS}.{COUNT}"))
}

#[test]
fn an_imported_mod_does_not_lower_a_row_count_and_later_rows_land_after_it() {
    let (db, kept) = built(&[("old", put(COUNT, "2")), ("new", add_set("mine"))], &["old"]);
    let db = db.unwrap();
    assert_eq!(count(&db).as_deref(), Some("4"));
    assert_eq!(
        db.get_text(&format!("{SETS}.TrackDataSet_3._metadata_"))
            .as_deref(),
        Some("mine")
    );
    assert_eq!(kept, [("old".to_owned(), 1)]);
}

#[test]
fn an_imported_mod_still_raises_a_count_and_any_other_addon_lowers_one() {
    let (db, kept) = built(&[("old", put(COUNT, "10"))], &["old"]);
    assert_eq!(count(&db.unwrap()).as_deref(), Some("10"));
    assert!(kept.is_empty());
    let (db, kept) = built(&[("pack", put(COUNT, "2"))], &["old"]);
    assert_eq!(count(&db.unwrap()).as_deref(), Some("2"));
    assert!(kept.is_empty());
}

#[test]
fn the_error_for_a_row_in_the_way_names_the_addon_that_lowered_the_count() {
    let (db, _) = built(&[("old", put(COUNT, "2")), ("new", add_set("mine"))], &[]);
    let error = db.expect_err("the row is in the way").to_string();
    assert!(error.contains("already exists"), "{error}");
    assert!(error.contains("old lowers the number of rows"), "{error}");
    assert!(error.contains("Turn old off"), "{error}");
}

#[test]
fn an_imported_mod_that_comes_later_cannot_cut_or_overwrite_another_addons_added_row() {
    let row = |field: &str| format!("{SETS}.TrackDataSet_3.{field}");
    let (db, kept) = built(&[("new", add_set("mine")), ("old", put(COUNT, "2"))], &["old"]);
    let db = db.unwrap();
    assert_eq!(count(&db).as_deref(), Some("4"));
    assert_eq!(db.get_text(&row("_metadata_")).as_deref(), Some("mine"));
    assert_eq!(kept, [("old".to_owned(), 1)]);

    let theirs = [
        ("new", add_set("mine")),
        ("old", put("TrackDataSet_3._metadata_", "theirs")),
        ("old", put("TrackDataSet_3.TrackData_0._metadata_", "theirs")),
    ];
    let (db, _) = built(&theirs, &["old"]);
    let db = db.unwrap();
    assert_eq!(db.get_text(&row("_metadata_")).as_deref(), Some("mine"));
    assert_eq!(
        db.get_text(&row("TrackData_0._metadata_")).as_deref(),
        Some("bahrain")
    );

    let mut same = theirs.clone();
    same[1].1 = put("TrackDataSet_3._metadata_", "mine");
    let (db, _) = built(&same, &["old"]);
    assert_eq!(db.unwrap().get_text(&row("_metadata_")).as_deref(), Some("mine"));

    let (db, _) = built(&theirs, &[]);
    assert_eq!(
        db.unwrap().get_text(&row("_metadata_")).as_deref(),
        Some("theirs")
    );
}
