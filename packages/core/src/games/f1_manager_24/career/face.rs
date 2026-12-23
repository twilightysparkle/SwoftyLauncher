//! The face a new person gets. The game shows a made-up person's picture by four columns of `Staff_BasicData`: the
//! gender, the group (`FaceType`), the number in the group (`FaceIndex`) and the age (`AgeType`).

use rusqlite::OptionalExtension;

use super::db::{Cell, Db, sql};
use crate::Result;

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

/// How many faces a group has in both ages. The older women of group 0 lack the eighth, so only those before it are
/// the same picture everywhere.
fn faces(female: bool, group: i64) -> i64 {
    match (female, group) {
        (true, 0) => 7,
        (true, _) => 10,
        (false, 0) => 35,
        (false, _) => 25,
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
            "SELECT Gender = 1, FaceType, \
             COALESCE(AgeType, ((SELECT Day FROM Player_State) - DOB) / 365.25 >= ?2, 1) <> 0, CountryID \
             FROM Staff_BasicData WHERE StaffID = ?1",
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
