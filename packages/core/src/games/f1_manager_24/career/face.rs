//! The faces of made-up people: the one a new person gets, and the ones a player picks from. The game shows a
//! made-up person's picture by four columns of `Staff_BasicData`: the gender, the group (`FaceType`), the place in
//! the group's list (`FaceIndex`) and the age (`AgeType`). A real person's photo goes by their `StaffID`.

use rusqlite::OptionalExtension;

use super::art::Face;
use super::db::{Cell, Db, sql};
use super::edit::{Edit, Writer};
use super::transfer;
use crate::{Error, Result};

/// The columns that decide on a made-up person's picture.
const COLUMNS: &[&str] = &[
    "Gender",
    "IsGeneratedStaff",
    "FaceType",
    "FaceIndex",
    "AgeType",
    "CountryID",
    "DOB",
];

const GROUPS: std::ops::RangeInclusive<i64> = 0..=4;

/// The age the game's own made-up people have the older pictures from.
const OLDER_FROM: f64 = 30.0;

/// Whether a person has the older pictures, 1 or 0: as the career says, else by their age.
const OLDER: &str = "COALESCE(AgeType, ((SELECT Day FROM Player_State) - DOB) / 365.25 >= ?2, 1) <> 0";

/// The people the game has a photo of, from the first `StaffID` to the last of each run.
const PHOTOS: &[(i64, i64)] = &[
    (1, 8),
    (10, 15),
    (17, 18),
    (20, 20),
    (22, 23),
    (26, 26),
    (28, 28),
    (30, 30),
    (32, 34),
    (37, 44),
    (47, 51),
    (53, 64),
    (74, 74),
    (76, 78),
    (80, 83),
    (87, 88),
    (91, 91),
    (94, 96),
    (99, 99),
    (102, 102),
    (104, 110),
    (112, 112),
    (114, 117),
    (119, 121),
    (123, 123),
    (125, 125),
    (127, 128),
    (130, 133),
    (135, 135),
    (140, 153),
    (155, 155),
    (157, 163),
    (165, 170),
    (172, 175),
    (177, 181),
    (183, 187),
    (189, 191),
    (193, 195),
    (242, 253),
    (255, 255),
    (263, 265),
    (267, 270),
    (272, 347),
    (361, 371),
    (373, 406),
    (408, 415),
    (417, 420),
    (422, 422),
    (425, 432),
    (434, 439),
    (771, 771),
];

/// How many pictures the game lists for a group at one age.
fn listed(female: bool, group: i64, older: bool) -> i64 {
    match (female, group) {
        (true, 0) if older => 9,
        (true, _) => 10,
        (false, 0) => 35,
        (false, _) => 25,
    }
}

/// How many faces of a group are at the same place in the lists of both ages: the older women of group 0 lack the
/// eighth.
fn faces(female: bool, group: i64) -> i64 {
    match (female, group) {
        (true, 0) => 7,
        _ => listed(female, group, true),
    }
}

/// What a new person copied from `source` gets so they don't look like them: a made-up person's face of the same
/// gender and age, in the group of `source` or of the people of their nationality, that the fewest people of the
/// career have. Empty for a career without the columns.
pub(super) fn fresh(db: &Db, source: i64) -> Result<Vec<(&'static str, Cell)>> {
    if !COLUMNS.iter().all(|c| db.has_column("Staff_BasicData", c)) {
        return Ok(Vec::new());
    }
    let (female, group, older, country): (bool, Option<i64>, bool, i64) = db
        .conn
        .query_row(
            &format!(
                "SELECT Gender = 1, FaceType, {OLDER}, CountryID FROM Staff_BasicData WHERE StaffID = ?1"
            ),
            rusqlite::params![source, OLDER_FROM],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .map_err(sql)?;
    let group = match group.filter(|g| GROUPS.contains(g)) {
        Some(group) => group,
        None => group_of(db, country)?,
    };
    let index = least_worn(db, female, group)?;
    Ok(vec![
        ("IsGeneratedStaff", Cell::Int(1)),
        ("FaceType", Cell::Int(group)),
        ("FaceIndex", Cell::Int(index)),
        ("AgeType", Cell::Int(i64::from(older))),
    ])
}

/// The group most of the career's made-up people from `country` have, else those from countries with the same names,
/// else all of them.
fn group_of(db: &Db, country: i64) -> Result<i64> {
    let names = match db.has_column("Countries", "StaffNameLocale") {
        true => {
            "sum(b.CountryID IN (SELECT o.CountryID FROM Countries o JOIN Countries h \
                 ON h.StaffNameLocale = o.StaffNameLocale WHERE h.CountryID = ?1))"
        }
        false => "0",
    };
    let found = db
        .conn
        .query_row(
            &format!(
                "SELECT b.FaceType FROM Staff_BasicData b \
                 WHERE b.IsGeneratedStaff = 1 AND b.FaceType BETWEEN ?2 AND ?3 GROUP BY b.FaceType \
                 ORDER BY sum(b.CountryID = ?1) DESC, {names} DESC, count(*) DESC, b.FaceType LIMIT 1"
            ),
            [country, *GROUPS.start(), *GROUPS.end()],
            |r| r.get(0),
        )
        .optional()
        .map_err(sql)?;
    Ok(found.unwrap_or(*GROUPS.start()))
}

/// The first of the group's faces that the fewest people have, at either age: a face's two ages may be one person.
fn least_worn(db: &Db, female: bool, group: i64) -> Result<i64> {
    db.conn
        .query_row(
            "WITH RECURSIVE face (n) AS (SELECT 0 UNION ALL SELECT n + 1 FROM face WHERE n + 1 < ?3) \
             SELECT n FROM face ORDER BY (SELECT count(*) FROM Staff_BasicData b WHERE b.IsGeneratedStaff = 1 \
             AND (b.Gender = 1) = ?1 AND b.FaceType = ?2 AND b.FaceIndex = n), n LIMIT 1",
            rusqlite::params![female, group, faces(female, group)],
            |r| r.get(0),
        )
        .map_err(sql)
}

/// The faces a person can have, at their age, and the one they have now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Faces {
    pub female: bool,
    older: bool,
    /// The group and place of the face they have.
    now: Option<(i64, i64)>,
}

impl Faces {
    fn list(&self, female: bool) -> impl Iterator<Item = (i64, i64)> + use<> {
        let older = self.older;
        GROUPS.flat_map(move |group| (0..listed(female, group, older)).map(move |index| (group, index)))
    }

    fn face(&self, female: bool, (look, index): (i64, i64)) -> Face {
        Face::Generated {
            female,
            look,
            older: self.older,
            index,
        }
    }

    /// How many faces there are for the person's gender.
    pub fn count(&self) -> usize {
        self.list(self.female).count()
    }

    /// Which of them the person has, from 0.
    pub fn at(&self) -> Option<usize> {
        self.list(self.female).position(|f| Some(f) == self.now)
    }

    /// The face after the one they have, or before it; round from the last to the first.
    pub fn step(&self, forward: bool) -> Face {
        let count = self.count();
        let to = match (self.at(), forward) {
            (Some(at), true) => (at + 1) % count,
            (Some(at), false) => (at + count - 1) % count,
            (None, true) => 0,
            (None, false) => count - 1,
        };
        let face = self.list(self.female).nth(to).unwrap_or((*GROUPS.start(), 0));
        self.face(self.female, face)
    }

    /// The face they get as a man or a woman: at the same place of the same group, or of a shorter list as far on
    /// as it goes round.
    pub fn as_gender(&self, female: bool) -> Face {
        let (group, index) = self.now.unwrap_or((*GROUPS.start(), 0));
        self.face(female, (group, index % listed(female, group, self.older)))
    }
}

/// The faces `staff` can have, or nothing for a real person, who has a photo or the place for one in the game. A
/// copy of a real person is not one: the game has no photo for it.
pub(super) fn of(db: &Db, staff: i64) -> Result<Option<Faces>> {
    if !COLUMNS.iter().all(|c| db.has_column("Staff_BasicData", c)) {
        return Ok(None);
    }
    let born = match db.has_column("Staff_BasicData", "DOB_ISO") {
        true => "(o.DOB_ISO = b.DOB_ISO AND b.DOB_ISO <> '1970-01-01') OR",
        false => "",
    };
    let (made, copy, female, group, index, older): (bool, bool, bool, Option<i64>, Option<i64>, bool) = db
        .conn
        .query_row(
            &format!(
                "SELECT IsGeneratedStaff = 1, EXISTS (SELECT 1 FROM Staff_BasicData o WHERE o.StaffID < b.StaffID \
                 AND ({born} (o.FirstName = b.FirstName AND o.LastName = b.LastName))), \
                 Gender = 1, FaceType, FaceIndex, {OLDER} FROM Staff_BasicData b WHERE StaffID = ?1"
            ),
            rusqlite::params![staff, OLDER_FROM],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            },
        )
        .map_err(sql)?;
    let photo = PHOTOS.iter().any(|(from, to)| (*from..=*to).contains(&staff));
    if !made && (photo || !copy) {
        return Ok(None);
    }
    let now = group
        .zip(index)
        .filter(|(g, i)| made && GROUPS.contains(g) && (0..listed(female, *g, older)).contains(i));
    Ok(Some(Faces { female, older, now }))
}

/// Gives `staff` the made-up face `face`, and its gender.
pub(super) fn set(w: &mut Writer, staff: i64, face: &Face) -> Result<()> {
    let name = transfer::name(w.db(), staff);
    let Some(faces) = of(w.db(), staff)? else {
        return Err(Error::Other(format!(
            "{name} is a real person and keeps their picture"
        )));
    };
    let &Face::Generated {
        female, look, index, ..
    } = face
    else {
        return Err(Error::Other("that is not one of the game's made-up faces".into()));
    };
    if !GROUPS.contains(&look) || !(0..listed(female, look, faces.older)).contains(&index) {
        return Err(Error::Other(format!(
            "the game has no face {index} in group {look}"
        )));
    }
    w.label(format!("{name}: Face"));
    for (column, value) in [
        ("Gender", i64::from(female)),
        ("IsGeneratedStaff", 1),
        ("FaceType", look),
        ("FaceIndex", index),
        ("AgeType", i64::from(faces.older)),
    ] {
        w.set(&Edit {
            table: "Staff_BasicData".into(),
            rowid: staff,
            column: column.into(),
            value: Cell::Int(value),
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::f1_manager_24::career::Career;
    use crate::games::f1_manager_24::career::tests::fixture;

    /// The fixture's career with the game's face columns: person 5 is made up with the face 2/3, person 6 is a
    /// made-up engineer without one, the others are real people.
    fn career(name: &str) -> (std::path::PathBuf, std::path::PathBuf, Career) {
        let (root, path) = fixture(name);
        let career = Career::open(&path).unwrap();
        career
            .db()
            .conn
            .execute_batch(
                "ALTER TABLE Staff_BasicData ADD COLUMN Gender INTEGER NOT NULL DEFAULT 0;
                 ALTER TABLE Staff_BasicData ADD COLUMN IsGeneratedStaff INTEGER NOT NULL DEFAULT 0;
                 ALTER TABLE Staff_BasicData ADD COLUMN FaceType INTEGER;
                 ALTER TABLE Staff_BasicData ADD COLUMN FaceIndex INTEGER;
                 ALTER TABLE Staff_BasicData ADD COLUMN AgeType INTEGER;
                 ALTER TABLE Countries ADD COLUMN StaffNameLocale INTEGER NOT NULL DEFAULT 0;
                 UPDATE Countries SET StaffNameLocale = CountryID;
                 INSERT INTO Countries VALUES (3, '[Nationality_Japan]', 'Japan', 3), (4, '[Nationality_Italy]', 'Italy', 2);
                 UPDATE Staff_BasicData SET IsGeneratedStaff = 1 WHERE StaffID IN (5, 6);
                 UPDATE Staff_BasicData SET FaceType = 2, FaceIndex = 3, AgeType = 0 WHERE StaffID = 5;",
            )
            .unwrap();
        (root, path, career)
    }

    /// The person's gender, generated flag, group, number and age.
    fn look(career: &Career, staff: i64) -> [Option<i64>; 5] {
        career
            .db()
            .conn
            .query_row(
                "SELECT Gender, IsGeneratedStaff, FaceType, FaceIndex, AgeType FROM Staff_BasicData WHERE StaffID = ?1",
                [staff],
                |r| Ok([r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?]),
            )
            .unwrap()
    }

    fn add(career: &mut Career, section: &str, from: Option<i64>) -> i64 {
        career.add_row(section, from).unwrap().0
    }

    #[test]
    fn every_new_driver_gets_a_face_nobody_else_has() {
        let (_, _, mut career) = career("face-differs");
        let mut seen = std::collections::BTreeSet::from([look(&career, 5)]);
        for n in 0..24 {
            let from = (n % 2 == 1).then_some(5);
            let id = add(&mut career, "drivers", from);
            let face = look(&career, id);
            assert_eq!(
                [face[0], face[1], face[2], face[4]],
                [Some(0), Some(1), Some(2), Some(0)]
            );
            assert!(face[3].is_some_and(|i| (0..25).contains(&i)), "{face:?}");
            assert!(seen.insert(face), "{face:?} is taken");
        }
        let id = add(&mut career, "drivers", None);
        assert_eq!(
            look(&career, id)[3],
            Some(0),
            "once every face is taken they start again"
        );
        assert_eq!(look(&career, 5), [Some(0), Some(1), Some(2), Some(3), Some(0)]);
    }

    #[test]
    fn a_copy_of_a_real_driver_gets_a_made_up_face_of_their_age_and_nationality() {
        let (_, _, mut career) = career("face-real");
        career
            .db()
            .conn
            .execute_batch(
                "UPDATE Staff_BasicData SET FaceType = 1, FaceIndex = 0, AgeType = 1 WHERE StaffID = 6;
                 UPDATE Staff_BasicData SET CountryID = 2 WHERE StaffID = 5;",
            )
            .unwrap();
        let older = add(&mut career, "drivers", Some(1));
        assert_eq!(
            look(&career, older),
            [Some(0), Some(1), Some(1), Some(1), Some(1)]
        );
        let younger = add(&mut career, "drivers", Some(2));
        assert_eq!(
            look(&career, younger),
            [Some(0), Some(1), Some(2), Some(0), Some(0)]
        );
        assert_eq!(
            look(&career, 1),
            [Some(0), Some(0), None, None, None],
            "the real driver stays"
        );

        for (country, group) in [(4, 2), (3, 1)] {
            assert_eq!(
                group_of(career.db(), country).unwrap(),
                group,
                "country {country}"
            );
        }
    }

    #[test]
    fn new_staff_get_their_own_faces_too() {
        let (_, _, mut career) = career("face-staff");
        let first = add(&mut career, "engineers", None);
        let second = add(&mut career, "engineers", None);
        assert_eq!(
            look(&career, first),
            [Some(0), Some(1), Some(2), Some(0), Some(1)]
        );
        assert_eq!(
            look(&career, second),
            [Some(0), Some(1), Some(2), Some(1), Some(1)]
        );
    }

    #[test]
    fn a_woman_only_gets_a_number_the_womens_pictures_have() {
        let (_, _, mut career) = career("face-woman");
        career
            .db()
            .conn
            .execute(
                "UPDATE Staff_BasicData SET Gender = 1, FaceType = 0, FaceIndex = 0 WHERE StaffID = 5",
                [],
            )
            .unwrap();
        let numbers: Vec<_> = (0..7)
            .map(|_| {
                let id = add(&mut career, "drivers", None);
                look(&career, id)[3].unwrap()
            })
            .collect();
        assert_eq!(numbers, [1, 2, 3, 4, 5, 6, 0]);
    }

    #[test]
    fn a_face_stays_through_edits_and_reopening() {
        let (root, path, mut career) = career("face-stays");
        let id = add(&mut career, "drivers", None);
        let face = look(&career, id);
        for (field, value) in [
            ("last", "Someone"),
            ("country", "Monaco"),
            ("born", "1980-01-01"),
            ("stat2", "80"),
        ] {
            career.set_field("drivers", id, field, value).unwrap();
        }
        add(&mut career, "drivers", None);
        assert_eq!(look(&career, id), face);
        career.save(&root).unwrap().expect("the edits are written");
        let again = Career::open(&path).unwrap();
        assert_eq!(look(&again, id), face);
    }

    #[test]
    fn next_and_previous_go_round_every_face_once() {
        let (_, _, mut career) = career("face-step");
        let start = career.faces(5).unwrap().unwrap();
        assert_eq!((start.count(), start.at()), (135, Some(35 + 25 + 3)));
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..135 {
            let next = career.faces(5).unwrap().unwrap().step(true);
            career.set_face(5, &next).unwrap();
            assert!(seen.insert(look(&career, 5)));
        }
        assert_eq!(career.faces(5).unwrap().unwrap(), start);
        career.set_face(5, &start.step(true)).unwrap();
        let back = career.faces(5).unwrap().unwrap().step(false);
        career.set_face(5, &back).unwrap();
        assert_eq!(career.faces(5).unwrap().unwrap(), start);
    }

    #[test]
    fn a_change_of_gender_keeps_to_the_pictures_there_are() {
        let (_, _, mut career) = career("face-gender");
        for (group, index, older, count) in [(0, 34, 1, 49), (0, 34, 0, 50), (3, 24, 1, 49)] {
            career
                .db()
                .conn
                .execute(
                    "UPDATE Staff_BasicData SET Gender = 0, FaceType = ?1, FaceIndex = ?2, AgeType = ?3 WHERE StaffID = 5",
                    [group, index, older],
                )
                .unwrap();
            let woman = career.faces(5).unwrap().unwrap().as_gender(true);
            career.set_face(5, &woman).unwrap();
            let faces = career.faces(5).unwrap().unwrap();
            assert!(faces.female && faces.at().is_some(), "{woman:?}");
            assert_eq!(faces.count(), count);
            assert_eq!(look(&career, 5)[2], Some(group));
        }
    }

    #[test]
    fn only_made_up_people_and_copies_change_their_face() {
        let (_, _, mut career) = career("face-who");
        assert!(career.faces(1).unwrap().is_none());
        let err = career.set_face(1, &career.faces(5).unwrap().unwrap().step(true));
        assert!(err.unwrap_err().to_string().contains("real person"));
        career
            .db()
            .conn
            .execute_batch(
                "ALTER TABLE Staff_BasicData ADD COLUMN DOB_ISO TEXT DEFAULT '1970-01-01';
                 UPDATE Staff_BasicData SET DOB_ISO = '1985-01-07' WHERE StaffID = 1;
                 INSERT INTO Staff_BasicData (StaffID, FirstName, LastName, CountryID, DOB, DOB_ISO)
                   SELECT 900, 'Renamed', 'Copy', CountryID, DOB, DOB_ISO FROM Staff_BasicData WHERE StaffID = 1;
                 INSERT INTO Staff_BasicData (StaffID, FirstName, LastName, CountryID, DOB)
                   VALUES (901, 'Real', 'Newcomer', 1, 36000);",
            )
            .unwrap();
        let copy = career.faces(900).unwrap().unwrap();
        assert_eq!(copy.at(), None);
        career.set_face(900, &copy.step(true)).unwrap();
        assert_eq!(look(&career, 900), [Some(0), Some(1), Some(0), Some(0), Some(1)]);
        assert!(career.faces(901).unwrap().is_none());
    }

    #[test]
    fn a_chosen_face_is_one_undo_and_changes_nothing_else() {
        let (root, path, mut career) = career("face-undo");
        let before = look(&career, 5);
        let rows = |c: &Career| -> Vec<(i64, String, i64, i64)> {
            c.db()
                .conn
                .prepare("SELECT StaffID, FirstName, CountryID, DOB FROM Staff_BasicData ORDER BY StaffID")
                .unwrap()
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
                .unwrap()
                .collect::<std::result::Result<_, _>>()
                .unwrap()
        };
        let kept = rows(&career);
        let woman = career.faces(5).unwrap().unwrap().as_gender(true);
        let made = career.set_face(5, &woman).unwrap();
        assert!(
            made.iter()
                .all(|c| c.edit.table == "Staff_BasicData" && c.edit.rowid == 5)
        );
        assert_ne!(look(&career, 5), before);
        assert_eq!(rows(&career), kept);
        career.undo().unwrap();
        assert_eq!(look(&career, 5), before);
        career.set_face(5, &woman).unwrap();
        let backup = career.save(&root).unwrap().expect("a backup is made first");
        assert!(backup.is_file());
        assert!(Career::open(&path).unwrap().faces(5).unwrap().unwrap().female);
    }

    #[test]
    fn a_season_that_ages_made_up_people_leaves_a_new_person_alone() {
        let (_, _, mut career) = career("face-season");
        career
            .db()
            .conn
            .execute_batch(
                "CREATE TABLE Custom_SW_SeasonStaff (StaffID INTEGER PRIMARY KEY);
                 CREATE TRIGGER SW_GeneratedStaffAge_OnDay AFTER UPDATE OF Day ON Player_State BEGIN
                   UPDATE Staff_BasicData SET DOB = DOB - 3650 WHERE IsGeneratedStaff = 1
                     AND StaffID NOT IN (SELECT StaffID FROM Custom_SW_SeasonStaff);
                 END;",
            )
            .unwrap();
        let born = |c: &Career, id: i64| c.db().cell("Staff_BasicData", id, "DOB").unwrap();
        let listed = |c: &Career| -> i64 {
            c.db()
                .conn
                .query_row("SELECT count(*) FROM Custom_SW_SeasonStaff", [], |r| r.get(0))
                .unwrap()
        };
        let real = add(&mut career, "drivers", Some(2));
        let made = add(&mut career, "drivers", None);
        assert_eq!(listed(&career), 2);
        let before = (born(&career, real), born(&career, made));
        career
            .db()
            .conn
            .execute("UPDATE Player_State SET Day = Day + 1", [])
            .unwrap();
        assert_eq!((born(&career, real), born(&career, made)), before);
        assert_eq!(
            born(&career, 5),
            Cell::Int(37000 - 3650),
            "the game's own still age"
        );

        career.undo().unwrap();
        assert_eq!(listed(&career), 1);
        career.remove_row("drivers", real).unwrap();
        assert_eq!(listed(&career), 0);
    }
}
