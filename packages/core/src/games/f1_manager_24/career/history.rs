//! Rewrite history: a session that has been run gets a new classification, and everything the game worked out from
//! it moves with it. The game keeps standings and records as running totals that it adds to after each session, so
//! the work after a write ([`follow_results`], [`follow_standings`]) moves them by the difference between the
//! classifications before and after: the totals of seasons from before the career, which hold whole real careers,
//! stay right that way too, and any change to a classification (a new order, one points cell) is followed the same.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use rusqlite::params_from_iter;
use serde::{Deserialize, Serialize};

use super::db::{Cell, Db, quote, sql};
use super::edit::{Change, Did, Edit, Writer};
use super::{Career, names};
use crate::{Error, Result};

/// The tables that hold a classification, in the order of [`Session`]'s kinds.
pub(super) const RESULT_TABLES: &[&str] = &[
    "Races_Results",
    "Races_SprintResults",
    "Races_FeatureRaceResults",
    "Races_QualifyingResults",
];
/// The championship tables, drivers' then teams'.
pub(super) const STANDING_TABLES: &[&str] = &["Races_DriverStandings", "Races_TeamStandings"];

/// A session with a classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Session {
    /// The grand prix of F1.
    Race,
    /// A sprint: F1's, or the shorter race of F2 and F3.
    Sprint,
    /// The longer race of F2 and F3.
    Feature,
    /// A part of qualifying: Q1 to Q3, or SQ1 to SQ3 of the sprint shootout; F2 and F3 have one part.
    Qualifying { stage: i64, shootout: bool },
}

impl Session {
    /// `race`, `sprint`, `feature`, `q1`..`q3`, `sq1`..`sq3`, `quali` (Q3).
    pub fn parse(text: &str) -> Option<Session> {
        let t = text.trim().to_ascii_lowercase();
        match t.as_str() {
            "race" | "gp" | "r" => return Some(Session::Race),
            "sprint" | "s" => return Some(Session::Sprint),
            "feature" | "f" => return Some(Session::Feature),
            "quali" | "qualifying" | "q" => {
                return Some(Session::Qualifying {
                    stage: 3,
                    shootout: false,
                });
            }
            _ => {}
        }
        let (shootout, n) = match t.strip_prefix("sq") {
            Some(n) => (true, n),
            None => (false, t.strip_prefix('q')?),
        };
        let stage: i64 = n.parse().ok()?;
        (1..=3)
            .contains(&stage)
            .then_some(Session::Qualifying { stage, shootout })
    }

    pub fn label(self) -> String {
        match self {
            Session::Race => "race".into(),
            Session::Sprint => "sprint".into(),
            Session::Feature => "feature race".into(),
            Session::Qualifying {
                stage,
                shootout: false,
            } => format!("Q{stage}"),
            Session::Qualifying {
                stage,
                shootout: true,
            } => format!("SQ{stage}"),
        }
    }

    fn table(self) -> usize {
        match self {
            Session::Race => 0,
            Session::Sprint => 1,
            Session::Feature => 2,
            Session::Qualifying { .. } => 3,
        }
    }
}

/// One car's line of a classification.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Entry {
    pub pos: i64,
    pub driver: i64,
    pub name: String,
    pub team: i64,
    pub team_name: String,
    pub dnf: bool,
    /// The place on the grid, for a grand prix.
    pub grid: Option<i64>,
    /// The driver's best lap in seconds, or the lap that set the qualifying place.
    pub best_lap: Option<f64>,
    pub points: i64,
    pub laps: Option<i64>,
}

/// A session's classification as the save has it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Classification {
    pub race: i64,
    pub season: i64,
    pub formula: i64,
    pub session: Session,
    pub track: String,
    pub entries: Vec<Entry>,
    /// The driver with the fastest lap, when the session has lap times.
    pub fastest: Option<i64>,
}

/// A place in a new classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finish {
    pub driver: i64,
    #[serde(default)]
    pub dnf: bool,
}

/// How a session's table keeps a classification: which columns go with the driver when he changes place, which stay
/// with the place (the gaps and times that make the order), and where its points and retirements are. The sprint's
/// average lap and race score stay with the place too: the game stores them as decimals in whole-number columns.
struct Spec {
    table: &'static str,
    season: &'static str,
    points: &'static str,
    dnf: Option<&'static str>,
    laps: Option<&'static str>,
    times: &'static [&'static str],
    driver: &'static [&'static str],
    lap: Option<&'static str>,
}

fn spec(table: usize) -> Spec {
    match table {
        0 => Spec {
            table: RESULT_TABLES[0],
            season: "Season",
            points: "Points",
            dnf: Some("DNF"),
            laps: Some("Laps"),
            times: &["Time"],
            driver: &[
                "DriverID",
                "TeamID",
                "FastestLap",
                "SuccessfulOvertakes",
                "FailedOvertakes",
                "SuccessfulDefends",
                "FailedDefends",
                "StartingPos",
                "FuelUsed",
                "Performance",
            ],
            lap: Some("FastestLap"),
        },
        1 => Spec {
            table: RESULT_TABLES[1],
            season: "SeasonID",
            points: "ChampionshipPoints",
            dnf: Some("DNF"),
            laps: Some("LapCount"),
            times: &["RaceTime", "TimeDeltaFromLead"],
            driver: &[
                "DriverID",
                "TeamID",
                "FastestLap",
                "GridPenalty",
                "IncidentSeverity",
                "Performance",
            ],
            lap: Some("FastestLap"),
        },
        2 => Spec {
            table: RESULT_TABLES[2],
            season: "SeasonID",
            points: "ChampionshipPoints",
            dnf: None,
            laps: Some("LapCount"),
            times: &["RaceTime", "TimeDeltaFromLead"],
            driver: &[
                "DriverID",
                "TeamID",
                "FastestLap",
                "AverageLap",
                "RaceScore",
                "IncidentSeverity",
                "PitStopTime",
                "Performance",
            ],
            lap: Some("FastestLap"),
        },
        _ => Spec {
            table: RESULT_TABLES[3],
            season: "SeasonID",
            points: "ChampionshipPoints",
            dnf: Some("DNF"),
            laps: None,
            times: &["FastestLap"],
            driver: &["DriverID", "TeamID", "LapCount", "GridPenalty"],
            lap: None,
        },
    }
}

/// A row of a table by column name.
#[derive(Debug, Clone)]
struct Line {
    rowid: i64,
    cells: HashMap<String, Cell>,
}

impl Line {
    fn of(rowid: i64, row: &[(String, Cell)]) -> Line {
        Line {
            rowid,
            cells: row.iter().cloned().collect(),
        }
    }

    fn get(&self, column: &str) -> Cell {
        self.cells.get(column).cloned().unwrap_or(Cell::Null)
    }

    fn int(&self, column: &str) -> i64 {
        self.get(column).int().unwrap_or_default()
    }

    fn has(&self, column: &str) -> bool {
        self.cells.contains_key(column)
    }

    /// The row as it was before the cells in `before` changed.
    fn revert(&mut self, before: &HashMap<String, Cell>) {
        for (column, value) in before {
            let key = self
                .cells
                .keys()
                .find(|k| k.eq_ignore_ascii_case(column))
                .cloned()
                .unwrap_or_else(|| column.clone());
            self.cells.insert(key, value.clone());
        }
    }
}

fn one<T: rusqlite::types::FromSql>(db: &Db, query: &str, args: &[i64]) -> Result<Option<T>> {
    match db
        .conn
        .query_row(query, params_from_iter(args), |r| r.get::<_, Option<T>>(0))
    {
        Ok(v) => Ok(v),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(e) => Err(sql(e)),
    }
}

/// The rows of `table` that match `filter` over `args`, in rowid order; none when the table isn't there.
fn select(db: &Db, table: &str, filter: &str, args: &[i64]) -> Result<Vec<Line>> {
    if db.table_name(table).is_err() {
        return Ok(Vec::new());
    }
    let names: Vec<String> = db.columns(table)?.into_iter().map(|c| c.name).collect();
    let query = format!(
        "SELECT rowid, {} FROM {} WHERE {filter} ORDER BY rowid",
        names.iter().map(|n| quote(n)).collect::<Vec<_>>().join(", "),
        quote(table)
    );
    db.conn
        .prepare(&query)
        .and_then(|mut st| {
            st.query_map(params_from_iter(args), |r| {
                let mut cells = HashMap::with_capacity(names.len());
                for (i, n) in names.iter().enumerate() {
                    cells.insert(n.clone(), r.get_ref(i + 1).map(Cell::of)?);
                }
                Ok(Line {
                    rowid: r.get(0)?,
                    cells,
                })
            })?
            .collect()
        })
        .map_err(sql)
}

/// The first row of `table` whose columns have the values `keys`.
fn record_row(db: &Db, table: &str, keys: &[(&str, i64)]) -> Result<Option<Line>> {
    let filter = keys
        .iter()
        .enumerate()
        .map(|(i, (c, _))| format!("{} = ?{}", quote(c), i + 1))
        .collect::<Vec<_>>()
        .join(" AND ");
    let args: Vec<i64> = keys.iter().map(|(_, v)| *v).collect();
    Ok(select(db, table, &filter, &args)?.into_iter().next())
}

fn row_line(db: &Db, table: &str, rowid: i64) -> Result<Option<Line>> {
    Ok(select(db, table, "rowid = ?1", &[rowid])?.into_iter().next())
}

/// One classification: a session of a race for a series.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    table: usize,
    season: i64,
    race: i64,
    formula: i64,
    stage: i64,
    shootout: bool,
}

impl Key {
    fn of(table: usize, l: &Line) -> Key {
        Key {
            table,
            season: l.int(spec(table).season),
            race: l.int("RaceID"),
            formula: match table {
                0 => 1,
                _ => l.get("RaceFormula").int().unwrap_or(1),
            },
            stage: if table == 3 { l.int("QualifyingStage") } else { 0 },
            shootout: table == 3 && l.int("SprintShootout") != 0,
        }
    }

    fn session(&self) -> Session {
        match self.table {
            0 => Session::Race,
            1 => Session::Sprint,
            2 => Session::Feature,
            _ => Session::Qualifying {
                stage: self.stage,
                shootout: self.shootout,
            },
        }
    }

    /// The classification's rows, first place first.
    fn lines(&self, db: &Db) -> Result<Vec<Line>> {
        let s = spec(self.table);
        let mut filter = format!("{} = ?1 AND RaceID = ?2", quote(s.season));
        let mut args = vec![self.season, self.race];
        if self.table != 0 {
            args.push(self.formula);
            filter.push_str(&format!(" AND coalesce(RaceFormula, 1) = ?{}", args.len()));
        }
        if self.table == 3 {
            args.push(self.stage);
            filter.push_str(&format!(" AND QualifyingStage = ?{}", args.len()));
            args.push(i64::from(self.shootout));
            filter.push_str(&format!(" AND SprintShootout = ?{}", args.len()));
        }
        let mut out = select(db, s.table, &filter, &args)?;
        out.sort_by_key(|l| l.int("FinishingPos"));
        Ok(out)
    }
}

struct Race {
    id: i64,
    season: i64,
    day: i64,
    track: i64,
    track_name: String,
    state: i64,
}

fn race(db: &Db, id: i64) -> Result<Race> {
    db.conn
        .query_row(
            "SELECT r.RaceID, r.SeasonID, r.Day, r.TrackID, rt.Name, r.State FROM Races r \
             JOIN Races_Tracks rt ON rt.TrackID = r.TrackID WHERE r.RaceID = ?1",
            [id],
            |r| {
                Ok(Race {
                    id: r.get(0)?,
                    season: r.get(1)?,
                    day: r.get(2)?,
                    track: r.get(3)?,
                    track_name: names::spaced(&names::pretty(&r.get::<_, String>(4)?)),
                    state: r.get(5)?,
                })
            },
        )
        .map_err(|_| Error::Other(format!("there is no race {id}")))
}

fn current_season(db: &Db) -> Result<i64> {
    one(db, "SELECT CurrentSeason FROM Player_State", &[])?
        .ok_or_else(|| Error::Other("the career has no current season".into()))
}

/// The first season of the career: totals of seasons from it on are the game's "since the game started" records.
fn start_season(db: &Db) -> Result<i64> {
    let start: Option<i64> = if db.table_name("Player_Record").is_ok() {
        one(db, "SELECT min(StartSeason) FROM Player_Record", &[])?
    } else {
        None
    };
    match start {
        Some(s) => Ok(s),
        None => current_season(db),
    }
}

fn fastest_of(s: &Spec, rows: &[Line]) -> Option<i64> {
    let lap = s.lap?;
    rows.iter()
        .filter_map(|l| {
            l.get(lap)
                .real()
                .filter(|t| *t > 0.0)
                .map(|t| (t, l.int("DriverID")))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, d)| d)
}

fn driver_name(db: &Db, id: i64) -> String {
    db.conn
        .query_row(
            "SELECT FirstName, LastName FROM Staff_BasicData WHERE StaffID = ?1",
            [id],
            |r| {
                Ok(format!(
                    "{} {}",
                    names::pretty(&r.get::<_, String>(0)?),
                    names::pretty(&r.get::<_, String>(1)?)
                ))
            },
        )
        .unwrap_or_else(|_| format!("Driver {id}"))
}

fn team_name(db: &Db, id: i64) -> String {
    let season = db.conn.query_row(
        "SELECT n.Name FROM Teams t JOIN temp.team_names n ON n.Key = t.TeamNameLocKey WHERE t.TeamID = ?1",
        [id],
        |r| r.get(0),
    );
    if let Ok(name) = season {
        return name;
    }
    db.conn
        .query_row("SELECT TeamName FROM Teams WHERE TeamID = ?1", [id], |r| {
            r.get_ref(0).map(|v| names::pretty(&Cell::of(v).text()))
        })
        .unwrap_or_else(|_| format!("Team {id}"))
}

fn key_for(db: &Db, race_id: i64, session: Session, formula: i64) -> Result<(Race, Key)> {
    let r = race(db, race_id)?;
    if session == Session::Race && formula != 1 {
        return Err(Error::Other(
            "only F1 has a grand prix; F2 and F3 have a feature race".into(),
        ));
    }
    if session == Session::Feature && formula == 1 {
        return Err(Error::Other("F1 has no feature race".into()));
    }
    let (stage, shootout) = match session {
        Session::Qualifying { stage, shootout } => (stage, shootout),
        _ => (0, false),
    };
    let key = Key {
        table: session.table(),
        season: r.season,
        race: r.id,
        formula,
        stage,
        shootout,
    };
    Ok((r, key))
}

/// The classification of `session` of the race `race_id` for the series `formula` (1 to 3).
pub fn classification(db: &Db, race_id: i64, session: Session, formula: i64) -> Result<Classification> {
    let (r, key) = key_for(db, race_id, session, formula)?;
    let s = spec(key.table);
    let rows = key.lines(db)?;
    let entries = rows
        .iter()
        .map(|l| {
            let driver = l.int("DriverID");
            let team = l.int("TeamID");
            Entry {
                pos: l.int("FinishingPos"),
                driver,
                name: driver_name(db, driver),
                team,
                team_name: team_name(db, team),
                dnf: s.dnf.is_some_and(|c| l.int(c) != 0),
                grid: (session == Session::Race).then(|| l.int("StartingPos")),
                best_lap: s.lap.or(s.times.first().copied()).and_then(|c| l.get(c).real()),
                points: l.int(s.points),
                laps: s.laps.map(|c| l.int(c)),
            }
        })
        .collect();
    Ok(Classification {
        race: r.id,
        season: r.season,
        formula,
        session,
        track: r.track_name,
        fastest: fastest_of(&s, &rows),
        entries,
    })
}

/// How a session scores: a ladder of points by place, doubled or not, with a point for the fastest lap in the top
/// ten or not; or, when no ladder fits what the save has, the points each place has now.
#[derive(Debug, Clone, PartialEq)]
enum Rule {
    Ladder {
        base: Vec<i64>,
        double: bool,
        fastest: bool,
    },
    Kept,
}

const F1_SPRINT: &[i64] = &[8, 7, 6, 5, 4, 3, 2, 1];
const F2_SPRINT: &[i64] = &[10, 8, 6, 5, 4, 3, 2, 1];
const F3_SPRINT: &[i64] = &[10, 9, 8, 7, 6, 5, 4, 3, 2, 1];
const FEATURE: &[i64] = &[25, 18, 15, 12, 10, 8, 6, 4, 2, 1];

impl Rule {
    fn points(&self, pos: i64, dnf: bool, fastest: bool) -> Option<i64> {
        let Rule::Ladder {
            base,
            double,
            fastest: bonus,
        } = self
        else {
            return None;
        };
        if dnf {
            return Some(0);
        }
        let i = usize::try_from(pos - 1).unwrap_or(usize::MAX);
        let p = base.get(i).copied().unwrap_or_default() * if *double { 2 } else { 1 };
        Some(p + i64::from(*bonus && fastest && pos <= 10))
    }
}

/// The game's points schemes, the one in force first.
fn schemes(db: &Db) -> Vec<Vec<i64>> {
    let rows: Vec<(i64, i64)> = db
        .conn
        .prepare(
            "SELECT PointScheme, Points FROM Regulations_NonTechnical_PointSchemes ORDER BY PointScheme, RacePos",
        )
        .and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
        .unwrap_or_default();
    let mut out: Vec<(i64, Vec<i64>)> = Vec::new();
    for (scheme, points) in rows {
        match out.last_mut() {
            Some((s, v)) if *s == scheme => v.push(points),
            _ => out.push((scheme, vec![points])),
        }
    }
    let current: Option<i64> = one(
        db,
        "SELECT CurrentValue FROM Regulations_Enum_Changes WHERE Name = 'PointScheme'",
        &[],
    )
    .unwrap_or(None);
    out.sort_by_key(|(s, _)| Some(*s) != current);
    out.into_iter().map(|(_, v)| v).collect()
}

/// The rule that gives every row of the session the points it has, given who has the fastest lap.
fn rule(db: &Db, key: &Key, s: &Spec, rows: &[Line], fastest: Option<i64>) -> Rule {
    let ladders: Vec<Vec<i64>> = match key.session() {
        Session::Qualifying { .. } => return Rule::Kept,
        Session::Race => schemes(db),
        Session::Sprint => [F1_SPRINT, F2_SPRINT, F3_SPRINT].map(<[i64]>::to_vec).to_vec(),
        Session::Feature => vec![FEATURE.to_vec()],
    };
    for base in ladders {
        for double in [false, true] {
            for bonus in [true, false] {
                let r = Rule::Ladder {
                    base: base.clone(),
                    double,
                    fastest: bonus,
                };
                let fits = rows.iter().all(|l| {
                    let dnf = s.dnf.is_some_and(|c| l.int(c) != 0);
                    r.points(l.int("FinishingPos"), dnf, fastest == Some(l.int("DriverID")))
                        == Some(l.int(s.points))
                });
                if fits {
                    return r;
                }
            }
        }
    }
    Rule::Kept
}

/// The cell edits that give a session the classification `order`, places as given (the game puts its retirements
/// last; the seasons before the career have some in between) and the fastest lap to `fastest`: the driver's own
/// columns move with him, the place keeps its gaps and
/// times, a finisher in a place a retirement had gets the time of the place before plus a second, and the points
/// follow the session's rule.
fn reorder(db: &Db, key: &Key, rows: &[Line], order: &[Finish], fastest: Option<i64>) -> Result<Vec<Edit>> {
    let s = spec(key.table);
    let have: BTreeSet<i64> = rows.iter().map(|l| l.int("DriverID")).collect();
    let given: BTreeSet<i64> = order.iter().map(|f| f.driver).collect();
    if given.len() != order.len() {
        return Err(Error::Other("a driver is in the new classification twice".into()));
    }
    if given != have {
        let list = |set: Vec<&i64>| {
            set.into_iter()
                .map(|d| driver_name(db, *d))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let missing = list(have.difference(&given).collect());
        let extra = list(given.difference(&have).collect());
        let mut why = String::from("the new classification must have the same drivers as the session");
        if !missing.is_empty() {
            why.push_str(&format!("; missing {missing}"));
        }
        if !extra.is_empty() {
            why.push_str(&format!("; not in it: {extra}"));
        }
        return Err(Error::Other(why));
    }
    if let Some(f) = fastest {
        if s.lap.is_none() {
            return Err(Error::Other(format!(
                "{} has no fastest lap",
                key.session().label()
            )));
        }
        if !have.contains(&f) {
            return Err(Error::Other(format!(
                "{} wasn't in the session",
                driver_name(db, f)
            )));
        }
    }
    let by_driver: HashMap<i64, &Line> = rows.iter().map(|l| (l.int("DriverID"), l)).collect();
    let old_fastest = fastest_of(&s, rows);
    let rule = rule(db, key, &s, rows, old_fastest);
    let mut lap_of: HashMap<i64, Cell> = HashMap::new();
    if let Some(lap) = s.lap {
        for l in rows {
            lap_of.insert(l.int("DriverID"), l.get(lap));
        }
        if let (Some(new), Some(old)) = (fastest, old_fastest)
            && new != old
        {
            let (a, b) = (lap_of[&new].clone(), lap_of[&old].clone());
            lap_of.insert(new, b);
            lap_of.insert(old, a);
        }
    }
    let new_fastest = fastest.or(old_fastest);
    let old_dnf = |l: &Line| s.dnf.is_some_and(|c| l.int(c) != 0);
    let mut out = Vec::new();
    let mut prev: Option<(Cell, Vec<Cell>)> = None;
    for (row, f) in rows.iter().zip(order) {
        let src = by_driver[&f.driver];
        let dnf = f.dnf && s.dnf.is_some();
        let pos = row.int("FinishingPos");
        let mut new: Vec<(&str, Cell)> = Vec::new();
        for c in s.driver {
            let v = match Some(*c) == s.lap {
                true => lap_of.get(&f.driver).cloned().unwrap_or(Cell::Null),
                false => src.get(c),
            };
            new.push((c, v));
        }
        if let Some(c) = s.dnf {
            new.push((c, Cell::Int(i64::from(dnf))));
        }
        let (laps, times): (Option<Cell>, Vec<Cell>) = if dnf {
            (
                s.laps.map(|c| src.get(c)),
                s.times.iter().map(|c| src.get(c)).collect(),
            )
        } else if !old_dnf(row) {
            (
                s.laps.map(|c| row.get(c)),
                s.times.iter().map(|c| row.get(c)).collect(),
            )
        } else {
            match prev.clone() {
                Some((pl, pt)) => (
                    s.laps.map(|_| pl),
                    pt.iter()
                        .map(|t| t.real().map_or(Cell::Null, |v| Cell::Real(v + 1.0)))
                        .collect(),
                ),
                None => (
                    s.laps.map(|c| src.get(c)),
                    s.times.iter().map(|c| src.get(c)).collect(),
                ),
            }
        };
        if let Some(c) = s.laps {
            new.push((c, laps.clone().unwrap_or(Cell::Null)));
        }
        for (c, v) in s.times.iter().zip(&times) {
            new.push((c, v.clone()));
        }
        if !dnf {
            prev = Some((laps.unwrap_or(Cell::Null), times));
        }
        if let Some(p) = rule.points(pos, dnf, new_fastest == Some(f.driver)) {
            new.push((s.points, Cell::Int(p)));
        }
        for (c, v) in new {
            if row.has(c) && !same(&row.get(c), &v) {
                out.push(Edit {
                    table: s.table.into(),
                    rowid: row.rowid,
                    column: c.into(),
                    value: v,
                });
            }
        }
    }
    Ok(out)
}

fn same(a: &Cell, b: &Cell) -> bool {
    match (a, b) {
        (Cell::Null, Cell::Null) => true,
        (Cell::Null, _) | (_, Cell::Null) => false,
        _ => match (a.real(), b.real()) {
            (Some(x), Some(y)) => (x - y).abs() < 1e-9,
            _ => a == b,
        },
    }
}

/// What one car's result adds to the records the game keeps.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Tally {
    starts: i64,
    finishes: i64,
    wins: i64,
    podiums: i64,
    poles: i64,
    fastest: i64,
    scoring: i64,
    points: i64,
    sprint_wins: i64,
    /// Championship points, which also count sprint, feature and pole points.
    standing: i64,
}

impl Tally {
    fn plus(self, o: Tally) -> Tally {
        Tally {
            starts: self.starts + o.starts,
            finishes: self.finishes + o.finishes,
            wins: self.wins + o.wins,
            podiums: self.podiums + o.podiums,
            poles: self.poles + o.poles,
            fastest: self.fastest + o.fastest,
            scoring: self.scoring + o.scoring,
            points: self.points + o.points,
            sprint_wins: self.sprint_wins + o.sprint_wins,
            standing: self.standing + o.standing,
        }
    }

    fn minus(self, o: Tally) -> Tally {
        Tally {
            starts: self.starts - o.starts,
            finishes: self.finishes - o.finishes,
            wins: self.wins - o.wins,
            podiums: self.podiums - o.podiums,
            poles: self.poles - o.poles,
            fastest: self.fastest - o.fastest,
            scoring: self.scoring - o.scoring,
            points: self.points - o.points,
            sprint_wins: self.sprint_wins - o.sprint_wins,
            standing: self.standing - o.standing,
        }
    }

    /// The record counters this tally moves, by their names in a driver's rows or (`team`) a team's.
    fn columns(&self, team: bool) -> Vec<(&'static str, i64)> {
        [
            ("TotalStarts", "TotalDriverStarts", self.starts),
            ("TotalFinishes", "TotalDriverFinishes", self.finishes),
            ("TotalWins", "TotalDriverWins", self.wins),
            ("TotalPodiums", "TotalDriverPodiums", self.podiums),
            ("TotalPoles", "TotalDriverPoles", self.poles),
            ("TotalFastestLaps", "TotalDriverFastestLaps", self.fastest),
            (
                "TotalPointsScoringFinishes",
                "TotalDriverPointsScoringFinishes",
                self.scoring,
            ),
            ("TotalPointsScored", "TotalDriverPoints", self.points),
            ("TotalSprintWins", "TotalDriverSprintWins", self.sprint_wins),
        ]
        .into_iter()
        .filter(|(_, _, n)| *n != 0)
        .map(|(d, t, n)| (if team { t } else { d }, n))
        .collect()
    }
}

/// What a line of `session` adds to its driver's records.
fn tally(session: Session, formula: i64, pos: i64, dnf: bool, points: i64, fastest: bool) -> Tally {
    let mut t = Tally {
        standing: points,
        ..Tally::default()
    };
    match session {
        Session::Race | Session::Feature => {
            t.starts = 1;
            t.finishes = i64::from(!dnf);
            t.wins = i64::from(pos == 1);
            t.podiums = i64::from(pos <= 3);
            t.scoring = i64::from(points > 0);
            t.points = points;
            t.fastest = i64::from(fastest && session == Session::Race);
        }
        Session::Sprint => t.sprint_wins = i64::from(pos == 1),
        Session::Qualifying { stage, shootout } => {
            t.poles = i64::from(formula == 1 && stage == 3 && !shootout && pos == 1);
        }
    }
    t
}

/// Cells to set after a write, collected so that several steps can add to one counter: each holds its newest
/// value, and only the ones that differ from the database are written.
#[derive(Default)]
struct Edits {
    order: Vec<(String, i64, String)>,
    values: HashMap<(String, i64, String), (Cell, String)>,
}

impl Edits {
    fn now(&self, db: &Db, table: &str, rowid: i64, column: &str) -> Result<Cell> {
        match self.values.get(&(table.to_owned(), rowid, column.to_owned())) {
            Some((v, _)) => Ok(v.clone()),
            None => db.cell(table, rowid, column),
        }
    }

    fn put(&mut self, table: &str, rowid: i64, column: &str, value: Cell, label: &str) {
        let key = (table.to_owned(), rowid, column.to_owned());
        if !self.values.contains_key(&key) {
            self.order.push(key.clone());
        }
        self.values.insert(key, (value, label.to_owned()));
    }

    /// Adds `n` to a counter; a record counter (`floor`) doesn't go below zero.
    #[allow(clippy::too_many_arguments)]
    fn add(
        &mut self,
        db: &Db,
        table: &str,
        rowid: i64,
        column: &str,
        n: i64,
        floor: bool,
        label: &str,
    ) -> Result<()> {
        let v = self.now(db, table, rowid, column)?.int().unwrap_or_default() + n;
        self.put(
            table,
            rowid,
            column,
            Cell::Int(if floor { v.max(0) } else { v }),
            label,
        );
        Ok(())
    }

    /// The row with the values set so far in place of its own.
    fn overlay(&self, table: &str, row: &Line) -> Line {
        let mut out = row.clone();
        for (k, (v, _)) in &self.values {
            if k.0 == table && k.1 == row.rowid {
                out.cells.insert(k.2.clone(), v.clone());
            }
        }
        out
    }

    /// Adds `delta` to the counters of a record row and sets the given first/last/best columns, each when the row
    /// has it.
    fn bump(
        &mut self,
        db: &Db,
        table: &str,
        row: &Line,
        delta: &[(&str, i64)],
        set: &[(&'static str, Cell)],
        label: &str,
    ) -> Result<()> {
        for (c, n) in delta {
            if *n != 0 && row.has(c) {
                self.add(db, table, row.rowid, c, *n, true, label)?;
            }
        }
        for (c, v) in set {
            if row.has(c) {
                self.put(table, row.rowid, c, v.clone(), label);
            }
        }
        Ok(())
    }

    fn write(self, w: &mut Writer) -> Result<()> {
        for key in self.order {
            let (value, label) = &self.values[&key];
            if same(&w.db().cell(&key.0, key.1, &key.2)?, value) {
                continue;
            }
            w.label(label.clone());
            w.set(&Edit {
                table: key.0.clone(),
                rowid: key.1,
                column: key.2.clone(),
                value: value.clone(),
            })?;
        }
        Ok(())
    }
}

/// One finish of a record holder, for working out the first, last and best of a record.
#[derive(Debug, Clone, Copy)]
struct Event {
    year: i64,
    day: i64,
    track: i64,
    pos: i64,
    points: i64,
}

/// The first/last/best columns of a record row, worked out from all its finishes.
fn firsts(events: &[Event], sprint: bool) -> Vec<(&'static str, Cell)> {
    let mut ev = events.to_vec();
    ev.sort_by_key(|e| (e.day, e.pos));
    let pick = |e: Option<&Event>| match e {
        Some(e) => (Cell::Int(e.year), Cell::Int(e.track)),
        None => (Cell::Null, Cell::Null),
    };
    let (b, by, bt) = match ev.iter().min_by_key(|e| (e.pos, e.day)) {
        Some(e) => (Cell::Int(e.pos), Cell::Int(e.year), Cell::Int(e.track)),
        None => (Cell::Null, Cell::Null, Cell::Null),
    };
    if sprint {
        return vec![
            ("BestSprintFinish", b),
            ("BestSprintFinishYear", by),
            ("BestSprintFinishTrackID", bt),
        ];
    }
    let (fw, fwt) = pick(ev.iter().find(|e| e.pos == 1));
    let (lw, lwt) = pick(ev.iter().rev().find(|e| e.pos == 1));
    let (fp, fpt) = pick(ev.iter().find(|e| e.pos <= 3));
    let (fs, fst) = pick(ev.iter().find(|e| e.points > 0));
    vec![
        ("BestFinish", b),
        ("BestFinishYear", by),
        ("BestFinishTrackID", bt),
        ("FirstWin", fw),
        ("FirstWinTrackID", fwt),
        ("LastWin", lw),
        ("LastWinTrackID", lwt),
        ("FirstPodium", fp),
        ("FirstPodiumTrackID", fpt),
        ("FirstPoints", fs),
        ("FirstPointsTrackID", fst),
    ]
}

/// The finishes in a kind of session of a driver (`who` = DriverID) or a team (`who` = TeamID) between two
/// seasons, for one team when `team` is given.
fn events(
    db: &Db,
    table: usize,
    formula: i64,
    who: (&str, i64),
    team: Option<i64>,
    seasons: (i64, i64),
) -> Result<Vec<Event>> {
    let s = spec(table);
    let mut q = format!(
        "SELECT x.{season}, r.Day, r.TrackID, x.FinishingPos, x.{points} FROM {t} x JOIN Races r ON r.RaceID = x.RaceID \
         WHERE x.{who} = ?1 AND x.{season} BETWEEN ?2 AND ?3",
        season = quote(s.season),
        points = quote(s.points),
        t = quote(s.table),
        who = quote(who.0),
    );
    let mut args = vec![who.1, seasons.0, seasons.1];
    if table != 0 {
        args.push(formula);
        q.push_str(&format!(" AND coalesce(x.RaceFormula, 1) = ?{}", args.len()));
    }
    if let Some(t) = team {
        args.push(t);
        q.push_str(&format!(" AND x.TeamID = ?{}", args.len()));
    }
    db.conn
        .prepare(&q)
        .and_then(|mut st| {
            st.query_map(params_from_iter(&args), |r| {
                Ok(Event {
                    year: r.get(0)?,
                    day: r.get(1)?,
                    track: r.get(2)?,
                    pos: r.get(3)?,
                    points: r.get::<_, Option<i64>>(4)?.unwrap_or_default(),
                })
            })?
            .collect()
        })
        .map_err(sql)
}

/// The first/last/best columns of a record that can't be worked out again from finishes (its seasons' rows are
/// gone, or it holds a whole real career): a better finish improves it, and a count that drops to zero clears it.
/// `counts` names the row's win, podium and scoring counters.
fn patch(
    row: &Line,
    delta: &Tally,
    counts: [&str; 3],
    e: Option<Event>,
    sprint: bool,
) -> Vec<(&'static str, Cell)> {
    let mut out = Vec::new();
    let best = if sprint {
        (
            "BestSprintFinish",
            "BestSprintFinishYear",
            "BestSprintFinishTrackID",
        )
    } else {
        ("BestFinish", "BestFinishYear", "BestFinishTrackID")
    };
    if let Some(e) = e
        && row.get(best.0).int().is_none_or(|b| b <= 0 || e.pos < b)
    {
        out.push((best.0, Cell::Int(e.pos)));
        out.push((best.1, Cell::Int(e.year)));
        out.push((best.2, Cell::Int(e.track)));
    }
    if sprint {
        return out;
    }
    let groups = [
        (
            delta.wins,
            counts[0],
            e.is_some_and(|e| e.pos == 1),
            ("FirstWin", "FirstWinTrackID"),
            Some(("LastWin", "LastWinTrackID")),
        ),
        (
            delta.podiums,
            counts[1],
            e.is_some_and(|e| e.pos <= 3),
            ("FirstPodium", "FirstPodiumTrackID"),
            None,
        ),
        (
            delta.scoring,
            counts[2],
            e.is_some_and(|e| e.points > 0),
            ("FirstPoints", "FirstPointsTrackID"),
            None,
        ),
    ];
    for (d, count, got, (first, first_track), last) in groups {
        if d < 0 && row.int(count) + d <= 0 {
            out.push((first, Cell::Null));
            out.push((first_track, Cell::Null));
            if let Some((l, lt)) = last {
                out.push((l, Cell::Null));
                out.push((lt, Cell::Null));
            }
        } else if d > 0
            && got
            && let Some(e) = e
        {
            if row.get(first).int().is_none_or(|y| e.year < y) {
                out.push((first, Cell::Int(e.year)));
                out.push((first_track, Cell::Int(e.track)));
            }
            if let Some((l, lt)) = last
                && row.get(l).int().is_none_or(|y| e.year >= y)
            {
                out.push((l, Cell::Int(e.year)));
                out.push((lt, Cell::Int(e.track)));
            }
        }
    }
    out
}

const DRIVER_COUNTS: [&str; 3] = ["TotalWins", "TotalPodiums", "TotalPointsScoringFinishes"];
const TEAM_COUNTS: [&str; 3] = [
    "TotalDriverWins",
    "TotalDriverPodiums",
    "TotalDriverPointsScoringFinishes",
];

/// The team the player ran on `day`.
fn player_team(db: &Db, day: i64) -> Result<Option<i64>> {
    let history: Option<i64> = if db.table_name("Player_History").is_ok() {
        one(
            db,
            "SELECT TeamID FROM Player_History WHERE StartDay <= ?1 AND (EndDay IS NULL OR EndDay >= ?1) \
             ORDER BY StartDay DESC LIMIT 1",
            &[day],
        )?
    } else {
        None
    };
    match history {
        Some(t) => Ok(Some(t)),
        None => one(db, "SELECT TeamID FROM Player", &[]),
    }
}

/// The season's latest race that has been run: the standings' "since the last race" columns are about it.
fn latest(db: &Db, season: i64) -> Result<Option<i64>> {
    one(
        db,
        "SELECT RaceID FROM Races WHERE SeasonID = ?1 AND State = 2 ORDER BY Day DESC LIMIT 1",
        &[season],
    )
}

/// How many of a season's races are over.
fn finished(db: &Db, season: i64) -> Result<i64> {
    Ok(one(
        db,
        "SELECT count(*) FROM Races WHERE SeasonID = ?1 AND State = 2",
        &[season],
    )?
    .unwrap_or_default())
}

/// A driver's (with his team's) part of a classification before and after the write.
#[derive(Debug, Clone, Copy, Default)]
struct Moved {
    before: Tally,
    after: Tally,
    /// His place after, when he is in it.
    pos: Option<i64>,
}

/// A results row a write changed: its cells' values before, or that it was added or taken away.
#[derive(Default)]
struct Touch {
    before: HashMap<String, Cell>,
    inserted: bool,
    deleted: Option<Vec<(String, Cell)>>,
}

/// Redoes what the game worked out from the classifications a write changed: both championships' points (and the
/// change since the last race when it is the season's latest), and every record the game keeps from them.
pub(super) fn follow_results(w: &mut Writer) -> Result<()> {
    let out = {
        let db = w.db();
        let mut touched: BTreeMap<(usize, i64), Touch> = BTreeMap::new();
        for c in w.changes() {
            let Some(t) = RESULT_TABLES
                .iter()
                .position(|t| t.eq_ignore_ascii_case(&c.edit.table))
            else {
                continue;
            };
            let e = touched.entry((t, c.edit.rowid)).or_default();
            match c.did {
                Did::Set if !e.inserted => {
                    e.before
                        .entry(c.edit.column.clone())
                        .or_insert_with(|| c.before.clone());
                }
                Did::Set => {}
                Did::Insert => e.inserted = e.before.is_empty() && e.deleted.is_none(),
                Did::Delete => e.deleted = Some(c.row.clone()),
            }
        }
        let mut keys: BTreeSet<Key> = BTreeSet::new();
        let mut was: BTreeMap<Key, Vec<Line>> = BTreeMap::new();
        for ((t, rowid), touch) in &touched {
            let now = match touch.deleted {
                Some(_) => None,
                None => row_line(db, RESULT_TABLES[*t], *rowid)?,
            };
            if let Some(n) = &now {
                keys.insert(Key::of(*t, n));
            }
            if touch.inserted {
                continue;
            }
            let base = match (&touch.deleted, &now) {
                (Some(row), _) => Some(Line::of(*rowid, row)),
                (None, Some(n)) => Some(n.clone()),
                (None, None) => None,
            };
            if let Some(mut b) = base {
                b.revert(&touch.before);
                let k = Key::of(*t, &b);
                keys.insert(k);
                was.entry(k).or_default().push(b);
            }
        }
        let mut out = Edits::default();
        for k in keys {
            let after = k.lines(db)?;
            let mut before: Vec<Line> = after
                .iter()
                .filter(|l| !touched.contains_key(&(k.table, l.rowid)))
                .cloned()
                .collect();
            before.extend(was.remove(&k).unwrap_or_default());
            before.sort_by_key(|l| l.int("FinishingPos"));
            follow_session(db, &mut out, &k, &before, &after)?;
        }
        out
    };
    out.write(w)
}

fn follow_session(db: &Db, out: &mut Edits, k: &Key, before: &[Line], after: &[Line]) -> Result<()> {
    let Ok(race) = race(db, k.race) else {
        return Ok(());
    };
    let session = k.session();
    let s = spec(k.table);
    let dnf = |l: &Line| s.dnf.is_some_and(|c| l.int(c) != 0);
    let (fb, fa) = (fastest_of(&s, before), fastest_of(&s, after));
    let line_tally = |l: &Line, fastest: Option<i64>| {
        tally(
            session,
            k.formula,
            l.int("FinishingPos"),
            dnf(l),
            l.int(s.points),
            fastest == Some(l.int("DriverID")),
        )
    };
    let mut moved: BTreeMap<(i64, i64), Moved> = BTreeMap::new();
    for l in before {
        let m = moved.entry((l.int("DriverID"), l.int("TeamID"))).or_default();
        m.before = m.before.plus(line_tally(l, fb));
    }
    for l in after {
        let m = moved.entry((l.int("DriverID"), l.int("TeamID"))).or_default();
        m.after = m.after.plus(line_tally(l, fa));
        let pos = l.int("FinishingPos");
        m.pos = Some(m.pos.map_or(pos, |p| p.min(pos)));
    }
    let what = format!("{} {} {}", race.track_name, race.season, session.label());
    let last = latest(db, race.season)? == Some(race.id);
    let mut drivers: BTreeMap<i64, i64> = BTreeMap::new();
    let mut teams: BTreeMap<i64, i64> = BTreeMap::new();
    for (&(d, t), m) in &moved {
        let n = m.after.standing - m.before.standing;
        *drivers.entry(d).or_default() += n;
        *teams.entry(t).or_default() += n;
    }
    for (t, holders) in [(0, &drivers), (1, &teams)] {
        let table = STANDING_TABLES[t];
        for (&holder, &n) in holders {
            if n == 0 {
                continue;
            }
            let (row, who) = match t {
                0 => (
                    record_row(
                        db,
                        table,
                        &[
                            ("SeasonID", race.season),
                            ("DriverID", holder),
                            ("RaceFormula", k.formula),
                        ],
                    )?,
                    driver_name(db, holder),
                ),
                _ => (
                    record_row(db, table, &[("SeasonID", race.season), ("TeamID", holder)])?,
                    team_name(db, holder),
                ),
            };
            let Some(row) = row else {
                continue;
            };
            let label = format!("{what}: {who}'s points");
            out.add(db, table, row.rowid, "Points", n, false, &label)?;
            if last && row.has("LastPointsChange") {
                out.add(db, table, row.rowid, "LastPointsChange", n, false, &label)?;
            }
        }
    }
    records(db, out, k, &race, before, after, &moved, &what)
}

/// Moves the drivers' and teams' records by what the write changed in a classification: the season's rows, the
/// career rows (since the game started, or before it for seasons before the career), the player's record and the
/// nationalities'. The first, last and best finishes are worked out again where the save still has every finish
/// they come from (F1 in the career's seasons, and the current season of F2 and F3), and patched elsewhere.
#[allow(clippy::too_many_arguments)]
fn records(
    db: &Db,
    out: &mut Edits,
    k: &Key,
    race: &Race,
    before: &[Line],
    after: &[Line],
    moved: &BTreeMap<(i64, i64), Moved>,
    what: &str,
) -> Result<()> {
    let session = k.session();
    let start = start_season(db)?;
    let now = current_season(db)?;
    let played = race.season >= start;
    let sprint = session == Session::Sprint;
    let finishes = matches!(session, Session::Race | Session::Sprint | Session::Feature);
    let complete = played && (k.formula == 1 || race.season == now);
    let s = spec(k.table);
    let points_of: HashMap<i64, i64> = after
        .iter()
        .map(|l| (l.int("DriverID"), l.int(s.points)))
        .collect();
    let event_of = |pos: i64, points: i64| Event {
        year: race.season,
        day: race.day,
        track: race.track,
        pos,
        points,
    };
    let career_driver = if played {
        "Staff_Driver_RaceRecordSinceGameStart"
    } else {
        "Staff_Driver_RaceRecordBeforeGameStart"
    };
    for (&(driver, team), m) in moved {
        let delta = m.after.minus(m.before);
        let cols = delta.columns(false);
        let e = m.pos.map(|p| event_of(p, m.after.points));
        let label = format!("{what}: {}'s record", driver_name(db, driver));
        let table = "Staff_Driver_RaceRecordPerSeason";
        if let Some(row) = record_row(
            db,
            table,
            &[("StaffID", driver), ("SeasonID", race.season), ("TeamID", team)],
        )? {
            let set = match (finishes, complete) {
                (true, true) => firsts(
                    &events(
                        db,
                        k.table,
                        k.formula,
                        ("DriverID", driver),
                        Some(team),
                        (race.season, race.season),
                    )?,
                    sprint,
                ),
                (true, false) => patch(&out.overlay(table, &row), &delta, DRIVER_COUNTS, e, sprint),
                _ => Vec::new(),
            };
            out.bump(db, table, &row, &cols, &set, &label)?;
        }
        if let Some(row) = record_row(db, career_driver, &[("StaffID", driver), ("Formula", k.formula)])? {
            let set = match (finishes, played && k.formula == 1) {
                (true, true) => firsts(
                    &events(db, k.table, k.formula, ("DriverID", driver), None, (start, now))?,
                    sprint,
                ),
                (true, false) => patch(
                    &out.overlay(career_driver, &row),
                    &delta,
                    DRIVER_COUNTS,
                    e,
                    sprint,
                ),
                _ => Vec::new(),
            };
            out.bump(db, career_driver, &row, &cols, &set, &label)?;
        }
        if k.formula == 1 && (delta.wins != 0 || delta.podiums != 0 || delta.starts != 0) {
            let country: Option<i64> = one(
                db,
                "SELECT CountryID FROM Staff_BasicData WHERE StaffID = ?1",
                &[driver],
            )?;
            if let Some(country) = country
                && let Some(row) = record_row(
                    db,
                    "Countries_RaceRecord",
                    &[("CountryID", country), ("Formula", 1)],
                )?
            {
                out.bump(
                    db,
                    "Countries_RaceRecord",
                    &row,
                    &[
                        ("TotalStarts", delta.starts),
                        ("TotalWins", delta.wins),
                        ("TotalPodiums", delta.podiums),
                    ],
                    &[],
                    &label,
                )?;
            }
        }
    }
    let mut by_team: BTreeMap<i64, Tally> = BTreeMap::new();
    for (&(_, team), m) in moved {
        let t = by_team.entry(team).or_default();
        *t = t.plus(m.after.minus(m.before));
    }
    let dnf = |l: &Line| s.dnf.is_some_and(|c| l.int(c) != 0);
    let any = |rows: &[Line], team: i64, f: &dyn Fn(&Line) -> bool| {
        i64::from(rows.iter().any(|l| l.int("TeamID") == team && f(l)))
    };
    let player = player_team(db, race.day)?;
    let career_team = if played {
        "Teams_RaceRecordSinceGameStart"
    } else {
        "Teams_RaceRecordBeforeGameStart"
    };
    for (&team, delta) in &by_team {
        let mut cols = delta.columns(true);
        if matches!(session, Session::Race | Session::Feature) {
            let finished = |l: &Line| !dnf(l);
            let podium = |l: &Line| l.int("FinishingPos") <= 3;
            cols.push((
                "TotalUniqueFinishes",
                any(after, team, &finished) - any(before, team, &finished),
            ));
            cols.push((
                "TotalUniquePodiums",
                any(after, team, &podium) - any(before, team, &podium),
            ));
        }
        cols.retain(|(_, n)| *n != 0);
        let best = moved
            .iter()
            .filter(|((_, t), _)| *t == team)
            .filter_map(|((d, _), m)| m.pos.map(|p| (p, points_of.get(d).copied().unwrap_or_default())))
            .min()
            .map(|(p, pts)| event_of(p, pts));
        let label = format!("{what}: {}'s record", team_name(db, team));
        let table = "Teams_RaceRecordPerSeason";
        if let Some(row) = record_row(db, table, &[("TeamID", team), ("SeasonID", race.season)])? {
            let set = match (finishes, complete) {
                (true, true) => firsts(
                    &events(
                        db,
                        k.table,
                        k.formula,
                        ("TeamID", team),
                        None,
                        (race.season, race.season),
                    )?,
                    sprint,
                ),
                (true, false) => patch(&out.overlay(table, &row), delta, TEAM_COUNTS, best, sprint),
                _ => Vec::new(),
            };
            out.bump(db, table, &row, &cols, &set, &label)?;
        }
        if let Some(row) = record_row(db, career_team, &[("TeamID", team)])? {
            let set = match (finishes, played && k.formula == 1) {
                (true, true) => firsts(
                    &events(db, k.table, k.formula, ("TeamID", team), None, (start, now))?,
                    sprint,
                ),
                (true, false) => patch(&out.overlay(career_team, &row), delta, TEAM_COUNTS, best, sprint),
                _ => Vec::new(),
            };
            out.bump(db, career_team, &row, &cols, &set, &label)?;
        }
        if played
            && k.formula == 1
            && player == Some(team)
            && let Some(row) = record_row(db, "Player_Record", &[("StartSeason", start)])?
        {
            out.bump(db, "Player_Record", &row, &cols, &[], &label)?;
        }
    }
    Ok(())
}

/// Puts the championships a write changed the points of back in order: points, then (for F1 in the career's
/// seasons) the most wins, the most second places and so on, then the order they had. The change since the last
/// race moves too when the write rewrote the season's latest race, unless that was its first, which the game leaves
/// without a change of place; for a season that is over, the championship counts and best places of the records
/// follow the new order.
pub(super) fn follow_standings(w: &mut Writer) -> Result<()> {
    let out = {
        let db = w.db();
        let mut keys: BTreeSet<(usize, i64, i64)> = BTreeSet::new();
        let mut races: BTreeSet<i64> = BTreeSet::new();
        for c in w.changes() {
            if let Some(t) = RESULT_TABLES
                .iter()
                .position(|t| t.eq_ignore_ascii_case(&c.edit.table))
            {
                let line = match c.did {
                    Did::Delete => Some(Line::of(c.edit.rowid, &c.row)),
                    _ => row_line(db, RESULT_TABLES[t], c.edit.rowid)?,
                };
                if let Some(l) = line {
                    races.insert(l.int("RaceID"));
                }
                continue;
            }
            let Some(t) = STANDING_TABLES
                .iter()
                .position(|t| t.eq_ignore_ascii_case(&c.edit.table))
            else {
                continue;
            };
            if c.did == Did::Set && !c.edit.column.eq_ignore_ascii_case("Points") {
                continue;
            }
            let line = match c.did {
                Did::Delete => Some(Line::of(c.edit.rowid, &c.row)),
                _ => row_line(db, STANDING_TABLES[t], c.edit.rowid)?,
            };
            if let Some(l) = line {
                keys.insert((t, l.int("SeasonID"), l.get("RaceFormula").int().unwrap_or(1)));
            }
        }
        let mut out = Edits::default();
        for (t, season, formula) in keys {
            let last = latest(db, season)?.is_some_and(|r| races.contains(&r)) && finished(db, season)? > 1;
            let moves = resort(db, &mut out, t, season, formula, last)?;
            championships(db, &mut out, t, season, formula, &moves)?;
        }
        out
    };
    out.write(w)
}

/// Puts one championship in order; gives each holder whose place changed as (holder, old place, new place). The
/// holders take the places the table has, in order: the seasons before the career skip the places of real drivers
/// the game doesn't have.
fn resort(
    db: &Db,
    out: &mut Edits,
    t: usize,
    season: i64,
    formula: i64,
    last: bool,
) -> Result<Vec<(i64, i64, i64)>> {
    let table = STANDING_TABLES[t];
    let holder = if t == 0 { "DriverID" } else { "TeamID" };
    let rows = select(
        db,
        table,
        "SeasonID = ?1 AND coalesce(RaceFormula, 1) = ?2",
        &[season, formula],
    )?;
    let countback = formula == 1 && season >= start_season(db)?;
    let mut keyed: Vec<(i64, Vec<usize>, i64, &Line)> = Vec::with_capacity(rows.len());
    for row in &rows {
        let places: Vec<i64> = match countback {
            true => db
                .conn
                .prepare(&format!(
                    "SELECT FinishingPos FROM Races_Results WHERE Season = ?1 AND {} = ?2",
                    quote(holder)
                ))
                .and_then(|mut s| s.query_map([season, row.int(holder)], |r| r.get(0))?.collect())
                .map_err(sql)?,
            false => Vec::new(),
        };
        let counts = (1..=30)
            .map(|p| places.iter().filter(|x| **x == p).count())
            .collect();
        keyed.push((row.int("Points"), counts, row.int("Position"), row));
    }
    keyed.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| a.2.cmp(&b.2))
    });
    let mut slots: Vec<i64> = keyed.iter().map(|k| k.2).collect();
    slots.sort_unstable();
    let mut moves = Vec::new();
    for ((_, _, old, row), &new) in keyed.iter().zip(&slots) {
        if new == *old {
            continue;
        }
        let id = row.int(holder);
        let who = match t {
            0 => driver_name(db, id),
            _ => team_name(db, id),
        };
        let label = format!("{season} F{formula} championship: {who}'s place");
        out.put(table, row.rowid, "Position", Cell::Int(new), &label);
        if last && row.has("LastPositionChange") {
            out.add(
                db,
                table,
                row.rowid,
                "LastPositionChange",
                new - old,
                false,
                &label,
            )?;
        }
        moves.push((id, *old, new));
    }
    Ok(moves)
}

/// Where a championship's counts and best place are kept in a record row.
struct Titles {
    season_table: &'static str,
    career: &'static str,
    holder: &'static str,
    counts: [&'static str; 2],
    best: [&'static str; 2],
}

fn titles(t: usize, played: bool) -> Titles {
    match t {
        0 => Titles {
            season_table: "Staff_Driver_RaceRecordPerSeason",
            career: if played {
                "Staff_Driver_RaceRecordSinceGameStart"
            } else {
                "Staff_Driver_RaceRecordBeforeGameStart"
            },
            holder: "StaffID",
            counts: ["TotalChampionshipWins", "TotalChampionshipPodiums"],
            best: ["BestChampionPlace", "BestChampionshipYear"],
        },
        _ => Titles {
            season_table: "Teams_RaceRecordPerSeason",
            career: if played {
                "Teams_RaceRecordSinceGameStart"
            } else {
                "Teams_RaceRecordBeforeGameStart"
            },
            holder: "TeamID",
            counts: [
                "TotalConstructorChampionshipWins",
                "TotalConstructorChampionshipPodiums",
            ],
            best: [
                "BestConstructorChampionshipPlace",
                "BestConstructorChampionshipYear",
            ],
        },
    }
}

/// The championship counters and best places of the records, when a finished season's final order changed: the
/// best place since the game started is worked out again from the final standings of the career's seasons, the one
/// before it can only get better.
fn championships(
    db: &Db,
    out: &mut Edits,
    t: usize,
    season: i64,
    formula: i64,
    moves: &[(i64, i64, i64)],
) -> Result<()> {
    if moves.is_empty() || season >= current_season(db)? {
        return Ok(());
    }
    let start = start_season(db)?;
    let played = season >= start;
    let at = titles(t, played);
    let flag = |pos: i64, n: i64| i64::from(pos <= n);
    for &(holder, old, new) in moves {
        let wins = flag(new, 1) - flag(old, 1);
        let podiums = flag(new, 3) - flag(old, 3);
        let delta = [(at.counts[0], wins), (at.counts[1], podiums)];
        let who = match t {
            0 => driver_name(db, holder),
            _ => team_name(db, holder),
        };
        let label = format!("{season} F{formula} championship: {who}'s record");
        let rows = select(
            db,
            at.season_table,
            &format!("{} = ?1 AND SeasonID = ?2", quote(at.holder)),
            &[holder, season],
        )?;
        for (i, row) in rows.iter().enumerate() {
            let set = match row.get(at.best[0]).int() {
                Some(p) if p == old => vec![(at.best[0], Cell::Int(new))],
                _ => Vec::new(),
            };
            let counts: &[(&str, i64)] = if i == 0 { &delta } else { &[] };
            out.bump(db, at.season_table, row, counts, &set, &label)?;
        }
        let row = match t {
            0 => record_row(db, at.career, &[("StaffID", holder), ("Formula", formula)])?,
            _ => record_row(db, at.career, &[("TeamID", holder)])?,
        };
        if let Some(row) = row {
            let mut set = Vec::new();
            if played {
                let filter = match t {
                    0 => format!(
                        "DriverID = ?1 AND SeasonID BETWEEN ?2 AND ?3 AND coalesce(RaceFormula, 1) = {formula}"
                    ),
                    _ => "TeamID = ?1 AND SeasonID BETWEEN ?2 AND ?3".to_owned(),
                };
                let done = select(
                    db,
                    STANDING_TABLES[t],
                    &filter,
                    &[holder, start, current_season(db)? - 1],
                )?;
                if let Some((place, year)) = done
                    .iter()
                    .map(|l| out.overlay(STANDING_TABLES[t], l))
                    .map(|l| (l.int("Position"), l.int("SeasonID")))
                    .min()
                {
                    set.push((at.best[0], Cell::Int(place)));
                    set.push((at.best[1], Cell::Int(year)));
                }
            } else if row.get(at.best[0]).int().is_none_or(|b| b <= 0 || new < b) {
                set.push((at.best[0], Cell::Int(new)));
                set.push((at.best[1], Cell::Int(season)));
            }
            out.bump(db, at.career, &row, &delta, &set, &label)?;
        }
        if t == 0 && formula == 1 && wins != 0 {
            let country: Option<i64> = one(
                db,
                "SELECT CountryID FROM Staff_BasicData WHERE StaffID = ?1",
                &[holder],
            )?;
            if let Some(country) = country
                && let Some(row) = record_row(
                    db,
                    "Countries_RaceRecord",
                    &[("CountryID", country), ("Formula", 1)],
                )?
            {
                out.bump(
                    db,
                    "Countries_RaceRecord",
                    &row,
                    &[("TotalChampionships", wins)],
                    &[],
                    &label,
                )?;
            }
        }
    }
    Ok(())
}

impl Career {
    /// The classification of a session of a race that has been run.
    pub fn classification(&self, race: i64, session: Session, formula: i64) -> Result<Classification> {
        classification(&self.db, race, session, formula)
    }

    /// Gives a session that has been run a new classification, `order` from first to last (the game classifies its
    /// retirements last), and optionally the fastest lap to another driver. The session's points, both
    /// championships and every record the game keeps move with it.
    pub fn rewrite(
        &mut self,
        race_id: i64,
        session: Session,
        formula: i64,
        order: &[Finish],
        fastest: Option<i64>,
    ) -> Result<Vec<Change>> {
        let (r, key) = key_for(&self.db, race_id, session, formula)?;
        if r.state != 2 {
            return Err(Error::Other(format!(
                "{} {}: the weekend isn't over; its results can be rewritten after the race",
                r.track_name, r.season
            )));
        }
        let rows = key.lines(&self.db)?;
        if rows.is_empty() {
            return Err(Error::Other(format!(
                "{} {}: the {} has no classification in the save (the game clears it after the season)",
                r.track_name,
                r.season,
                session.label()
            )));
        }
        let edits = reorder(&self.db, &key, &rows, order, fastest)?;
        let place: HashMap<i64, i64> = rows.iter().map(|l| (l.rowid, l.int("FinishingPos"))).collect();
        let what = format!("{} {} {}", r.track_name, r.season, session.label());
        self.write(|w| {
            for e in &edits {
                w.label(format!(
                    "{what}: P{} {}",
                    place.get(&e.rowid).copied().unwrap_or_default(),
                    e.column
                ));
                w.set(e)?;
            }
            Ok(())
        })
        .map(|(_, made)| made)
    }

    /// Sets the points of a driver (or, with `team`, a team) in a season's championship, which puts it in order
    /// again; for a season that is over, the championship counts in the records follow. This is how the champions
    /// of seasons before the career, whose results the save doesn't keep, change.
    pub fn set_standing(
        &mut self,
        season: i64,
        formula: i64,
        team: bool,
        holder: i64,
        points: i64,
    ) -> Result<Vec<Change>> {
        let (row, who) = match team {
            true => (
                record_row(
                    &self.db,
                    STANDING_TABLES[1],
                    &[("SeasonID", season), ("TeamID", holder)],
                )?,
                team_name(&self.db, holder),
            ),
            false => (
                record_row(
                    &self.db,
                    STANDING_TABLES[0],
                    &[
                        ("SeasonID", season),
                        ("DriverID", holder),
                        ("RaceFormula", formula),
                    ],
                )?,
                driver_name(&self.db, holder),
            ),
        };
        let Some(row) = row else {
            return Err(Error::Other(format!(
                "{who} isn't in the F{formula} championship of {season}"
            )));
        };
        let edit = Edit {
            table: STANDING_TABLES[usize::from(team)].into(),
            rowid: row.rowid,
            column: "Points".into(),
            value: Cell::Int(points),
        };
        self.write(|w| {
            w.label(format!("{season} F{formula} championship: {who}'s points"));
            w.set(&edit)
        })
        .map(|(_, made)| made)
    }
}
