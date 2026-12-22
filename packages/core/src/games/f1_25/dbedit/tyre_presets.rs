use std::collections::BTreeSet;

use swofty_formats::gvdb::Gvdb;
use swofty_formats::hash::fnv1a64;

const PRESETS: &str = "tyres.allocation_tyre_presets";
const PRESET: &str = "TyresPerSessionPreset";
const TRACK_SETS: &str = "track_data.game_setup";
const SESSIONS: [&str; 9] = [
    "Qualifying1",
    "Qualifying2",
    "Qualifying3",
    "SprintShootout1",
    "SprintShootout2",
    "SprintShootout3",
    "Race",
    "Race2",
    "Race3",
];
const DRY_OPTIONS: usize = 3;
const SHOWN_SETS: u32 = 3;

/// A preset that handed out fewer dry sets than the softer one for a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShortPreset {
    /// The record the missing sets were added to.
    pub key: u64,
    /// The softer preset's record for the same session.
    pub softer_key: u64,
    /// `balanced`, `harder_monaco`.
    pub preset: String,
    pub softer: String,
    pub session: &'static str,
    /// The preset's tyres for the session, with the missing sets added.
    pub tyres: String,
}

impl ShortPreset {
    /// The warning naming `by`, the addon that wrote the presets.
    pub fn line(&self, by: &str) -> String {
        format!(
            "{by}: tyre allocation {}: {} has fewer dry sets than {}, which crashes the game; added the missing sets, now {}",
            self.preset, self.session, self.softer, self.tyres
        )
    }
}

fn counts(value: &str) -> Vec<u32> {
    value.split(',').map(|n| n.trim().parse().unwrap_or(0)).collect()
}

fn dry(counts: &[u32]) -> u32 {
    counts
        .iter()
        .take(DRY_OPTIONS)
        .fold(0, |a, &n| a.saturating_add(n))
}

/// `have` with sets of `softer`'s dry compounds added until it has as many dry
/// sets as the allocation screen shows of `softer`; `None` when it already does.
fn topped_up(softer: &str, have: &str) -> Option<String> {
    let softer = counts(softer);
    let mut have = counts(have);
    let mut need = dry(&softer).min(SHOWN_SETS).saturating_sub(dry(&have));
    if need == 0 {
        return None;
    }
    have.resize(have.len().max(softer.len()), 0);
    for (have, &softer) in have.iter_mut().zip(&softer).take(DRY_OPTIONS) {
        let add = softer.saturating_sub(*have).min(need);
        *have += add;
        need -= add;
    }
    Some(have.iter().map(u32::to_string).collect::<Vec<_>>().join(","))
}

fn rows(db: &Gvdb, container: &str, row: &str) -> impl Iterator<Item = String> + use<> {
    let prefix = format!("{container}.{row}_");
    (0..db.instance_count(container, row).unwrap_or(0)).map(move |i| format!("{prefix}{i}"))
}

/// The (softer, balanced or harder) preset labels the tracks' tyre data pairs.
fn paired(db: &Gvdb) -> BTreeSet<(String, String)> {
    let mut out = BTreeSet::new();
    for set in rows(db, TRACK_SETS, "TrackDataSet") {
        for track in rows(db, &set, "TrackData") {
            for tyres in rows(db, &track, "TyreData") {
                let label = |field: &str| db.get_text(&format!("{tyres}.{field}")).filter(|l| !l.is_empty());
                let Some(softer) = label("softer_preset") else {
                    continue;
                };
                for other in ["balanced_preset", "harder_preset"].into_iter().filter_map(label) {
                    out.insert((softer.clone(), other));
                }
            }
        }
    }
    out
}

/// Adds the dry sets a balanced or harder preset lacks against the softer
/// preset its tracks pair it with, for each qualifying and race session. The
/// tyre allocation screen lays a session out from the softer preset, up to
/// three dry sets, and the game exits when the preset it shows has no set for
/// one of those places.
pub fn keep_tyre_presets(db: &mut Gvdb) -> Vec<ShortPreset> {
    let presets: Vec<(String, String)> = rows(db, PRESETS, PRESET)
        .filter_map(|row| Some((db.get_text(&format!("{row}._metadata_"))?, row)))
        .collect();
    let row = |label: &str| presets.iter().find(|(l, _)| l == label).map(|(_, row)| row);
    let mut out = Vec::new();
    for (softer, preset) in paired(db) {
        let (Some(from), Some(to)) = (row(&softer), row(&preset)) else {
            continue;
        };
        for session in SESSIONS {
            let (from, to) = (format!("{from}.{session}"), format!("{to}.{session}"));
            let (Some(want), Some(have)) = (db.get_text(&from), db.get_text(&to)) else {
                continue;
            };
            let Some(tyres) = topped_up(&want, &have) else {
                continue;
            };
            if db.set(&to, tyres.as_str(), None).is_ok() {
                out.push(ShortPreset {
                    key: fnv1a64(to),
                    softer_key: fnv1a64(from),
                    preset: preset.clone(),
                    softer: softer.clone(),
                    session,
                    tyres,
                });
            }
        }
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use swofty_formats::gvdb::{Gvdb, Record};
    use swofty_formats::hash::fnv1a64;

    use super::*;
    use crate::dbedit::Catalog;
    use crate::dbedit::package::{self, Package};
    use crate::dbedit::rows::tests::game;
    use crate::store::Store;

    const FIELDS: [&str; 5] = [
        "Practice1",
        "Qualifying1",
        "Qualifying3",
        "SprintShootout3",
        "Race",
    ];
    const STOCK: [&str; 5] = ["0,1,1,0,0", "2,0,0,0,0", "1,0,0,0,0", "1,0,0,0,0", "0,1,1,0,0"];

    pub(crate) fn key(preset: usize, field: &str) -> String {
        format!("{PRESETS}.{PRESET}_{preset}.{field}")
    }

    /// Softer (row 0) and balanced (row 1) presets a track pairs, under names
    /// that share no prefix.
    pub(crate) fn stock() -> Gvdb {
        let set = format!("{TRACK_SETS}.TrackDataSet_0");
        let tyres = format!("{set}.TrackData_0.TyreData_0");
        let mut r = vec![
            Record::new(&format!("{PRESETS}._{PRESET}_instancecount_"), 0, "2"),
            Record::new(&format!("{TRACK_SETS}._TrackDataSet_instancecount_"), 0, "1"),
            Record::new(&format!("{set}._TrackData_instancecount_"), 0, "1"),
            Record::new(&format!("{set}.TrackData_0._TyreData_instancecount_"), 0, "1"),
            Record::new(&format!("{tyres}.softer_preset"), 4, "f1_1990_softer"),
            Record::new(&format!("{tyres}.balanced_preset"), 4, "f1_1990"),
        ];
        for (i, label) in ["f1_1990_softer", "f1_1990"].into_iter().enumerate() {
            r.push(Record::new(&key(i, "_metadata_"), 4, label));
            for (field, value) in FIELDS.iter().zip(STOCK) {
                r.push(Record::new(&key(i, field), 7, value));
            }
        }
        Gvdb::new(r)
    }

    fn kept(edits: &[(usize, &str, &str)]) -> (Gvdb, Vec<ShortPreset>) {
        let mut db = stock();
        for (preset, field, value) in edits {
            db.set(&key(*preset, field), *value, None).unwrap();
        }
        let short = keep_tyre_presets(&mut db);
        (db, short)
    }

    fn tyres(db: &Gvdb, preset: usize, field: &str) -> String {
        db.get_text(&key(preset, field)).unwrap()
    }

    #[test]
    fn only_the_missing_dry_sets_are_added() {
        let (db, short) = kept(&[(1, "Qualifying1", "0,0,1,2,1")]);
        assert_eq!(tyres(&db, 1, "Qualifying1"), "1,0,1,2,1");
        assert_eq!(short.len(), 1);
    }

    #[test]
    fn wet_sets_do_not_count_towards_either_preset() {
        let (db, short) = kept(&[(0, "Qualifying1", "1,0,0,2,0"), (1, "Qualifying1", "1,0,0,0,0")]);
        assert!(short.is_empty());
        assert_eq!(tyres(&db, 1, "Qualifying1"), "1,0,0,0,0");
        let (db, _) = kept(&[(1, "Qualifying1", "1,0,0,2,0")]);
        assert_eq!(tyres(&db, 1, "Qualifying1"), "2,0,0,2,0");
    }

    #[test]
    fn third_qualifying_and_the_sprint_shootout_are_kept_and_practice_is_left() {
        let (db, short) = kept(&[
            (1, "Practice1", "0,0,0,0,0"),
            (1, "Qualifying3", "0,0,0,0,0"),
            (1, "SprintShootout3", "0,0,0,0,0"),
        ]);
        assert_eq!(tyres(&db, 1, "Practice1"), "0,0,0,0,0");
        assert_eq!(tyres(&db, 1, "Qualifying3"), "1,0,0,0,0");
        assert_eq!(tyres(&db, 1, "SprintShootout3"), "1,0,0,0,0");
        assert_eq!(
            short.iter().map(|s| s.session).collect::<Vec<_>>(),
            ["Qualifying3", "SprintShootout3"]
        );
    }

    #[test]
    fn no_more_sets_are_added_than_the_screen_shows() {
        let (db, _) = kept(&[(0, "Race", "0,3,3,0,0"), (1, "Race", "0,0,0,0,0")]);
        assert_eq!(tyres(&db, 1, "Race"), "0,3,0,0,0");
    }

    fn export(edits: &[(usize, &str, &str)], name: &str) -> (Result<Vec<String>, String>, Option<Gvdb>) {
        let root = std::env::temp_dir().join(format!("swofty-tyre-presets-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        let s = Store::new(root.clone());
        let stock = stock();
        let cat = Catalog::load(&stock.to_bytes()).unwrap();
        let mut p = Package::create(&s, "test").unwrap();
        for (preset, field, value) in edits {
            p.edits.set(&cat, fnv1a64(key(*preset, field)), value).unwrap();
        }
        p.save(&s, &cat).unwrap();
        let game = game(&s, &stock);
        let out = root.join("game.zip");
        let done = package::export_game_files(&s, &game, &[p.id.clone()], &out)
            .map(|d| d.warnings)
            .map_err(|e| e.to_string());
        let db = done.is_ok().then(|| {
            let mut z = zip::ZipArchive::new(std::fs::File::open(&out).unwrap()).unwrap();
            let mut bytes = Vec::new();
            std::io::Read::read_to_end(&mut z.by_name(crate::build::GVDB).unwrap(), &mut bytes).unwrap();
            Gvdb::parse(&bytes).unwrap()
        });
        std::fs::remove_dir_all(&root).ok();
        (done, db)
    }

    #[test]
    fn an_export_names_the_addon_that_raised_softer() {
        let (done, db) = export(&[(0, "Qualifying1", "3,0,0,0,0")], "softer");
        assert_eq!(tyres(&db.unwrap(), 1, "Qualifying1"), "3,0,0,0,0");
        assert_eq!(
            done.unwrap(),
            [
                "test: tyre allocation f1_1990: Qualifying1 has fewer dry sets than f1_1990_softer, which crashes the game; added the missing sets, now 3,0,0,0,0"
            ]
        );
    }

    #[test]
    fn an_export_left_with_no_change_says_why() {
        let (done, _) = export(&[(1, "Qualifying1", "1,0,0,0,0")], "nothing");
        assert_eq!(
            done.unwrap_err(),
            "these addons change nothing in this game's database: test: tyre allocation f1_1990: Qualifying1 has fewer dry sets than f1_1990_softer, which crashes the game; added the missing sets, now 2,0,0,0,0"
        );
    }
}
