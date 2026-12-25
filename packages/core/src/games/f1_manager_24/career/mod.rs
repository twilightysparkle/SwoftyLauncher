//! The Career Mode Editor for F1 Manager 2024: a career save's database opened for editing, sections over the
//! tables a player edits, and every other table as it is. Edits stay in a working copy until [`Career::save`]
//! writes the save back, after a backup.

pub mod art;
pub mod calendar;
pub mod compare;
pub mod db;
pub mod dress;
#[cfg(test)]
mod dress_tests;
pub mod edit;
pub mod face;
mod game_names;
pub mod grid;
pub mod history;
pub mod inbox;
pub mod loc;
pub mod names;
pub mod news;
mod person;
pub mod presets;
#[cfg(test)]
mod race_tests;
pub mod rounds;
pub mod sections;
pub mod strings;
pub mod swap;
#[cfg(test)]
mod swap_tests;
#[cfg(test)]
pub(crate) mod tests;
mod transfer;
pub mod weather;

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

pub use db::{Affinity, Cell, Column, Db, Page, Row, Table};
pub use edit::{Change, Check, Did, Edit, Hint, Writer};
pub use sections::{
    CarStat, CellRef, CellView, ChildView, FieldView, Kind, RowOps, RowView, Section, TeamInfo, View,
};

use super::saves::gvas::{Text, Value};
use super::saves::{self, Meta, Save};
use crate::{Error, Result, io_err};

/// A place a search found: a section's row, or a table of the database when `row` is None (`section` is then the
/// table's name).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Hit {
    pub section: String,
    pub title: String,
    pub row: Option<i64>,
    pub label: String,
}

/// How many writes [`Career::undo`] can take back.
const UNDO_STEPS: usize = 30;

/// The database as it was before one write, compressed, with the change list and edit count it had then and the
/// write's label.
struct Step {
    db: Vec<u8>,
    changes: usize,
    edits: usize,
    label: String,
}

/// A career save open in the editor.
pub struct Career {
    pub path: PathBuf,
    save: Save,
    db: Db,
    links: Vec<(String, i64, String)>,
    changes: Vec<Change>,
    edits: usize,
    replaced: bool,
    revision: u64,
    undo: VecDeque<Step>,
    track_names: Vec<(i64, String)>,
    dress: dress::Dress,
}

impl Career {
    pub fn open(path: &Path) -> Result<Career> {
        Career::of(path, saves::read(path)?)
    }

    /// [`Career::open`] with the team names and logos of the season pack the save's career type is from, read from
    /// the addons on in the data folder `root`.
    pub fn open_dressed(path: &Path, root: &Path) -> Result<Career> {
        let mut career = Career::open(path)?;
        let kind =
            saves::career_type::of(root, path).map_or_else(|| saves::career_type::STOCK.to_owned(), |t| t.id);
        let tables = saves::career_type::custom_tables(&career.save.db)?;
        career.dress = dress::Dress::of(root, &kind, &tables);
        career.db.name_teams(&career.dress.names)?;
        Ok(career)
    }

    /// The season pack's name for the team the load screen shows, if it has one.
    pub fn season_team(&self) -> Option<String> {
        self.dress.names.get(&self.meta()?.team).cloned()
    }

    pub fn of(path: &Path, save: Save) -> Result<Career> {
        let db = Db::open(&save.db)?;
        let links = db.broken_links()?;
        Ok(Career {
            path: path.to_path_buf(),
            save,
            db,
            links,
            changes: Vec::new(),
            edits: 0,
            replaced: false,
            revision: 0,
            undo: VecDeque::new(),
            track_names: Vec::new(),
            dress: dress::Dress::default(),
        })
    }

    /// Names the slots the custom tracks of the addons on take after their tracks, so the editor's lists show
    /// Bahrain Reverse where the save says Sochi. It holds across undo, discard and import.
    pub fn name_tracks(&mut self, customs: &[swap::Custom]) -> Result<()> {
        let names: Vec<(i64, String)> = customs.iter().map(|c| (c.slot, c.track.name.clone())).collect();
        self.db.name_tracks(&names)?;
        self.track_names = names;
        self.revision += 1;
        Ok(())
    }

    fn named(&self, db: Db) -> Result<Db> {
        db.name_tracks(&self.track_names)?;
        db.name_teams(&self.dress.names)?;
        Ok(db)
    }

    pub fn db(&self) -> &Db {
        &self.db
    }

    /// The career's description as the save has it now.
    pub fn meta(&self) -> Option<Meta> {
        self.save.meta()
    }

    /// The edits made since the save was opened or last written, oldest first.
    pub fn changes(&self) -> &[Change] {
        &self.changes
    }

    /// How many edits the player made since the save was opened or last written: one for each write that changed
    /// anything, however many cells it moved.
    pub fn edits(&self) -> usize {
        self.edits
    }

    /// A number that changes whenever the database does: an edit, a discard or an import.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Whether there is anything [`Career::save`] would write.
    pub fn dirty(&self) -> bool {
        self.replaced || !self.changes.is_empty()
    }

    /// The rows of a section, or of a list under a row of one (`section/list/row`).
    pub fn view(&self, section: &str) -> Result<View> {
        sections::view(&self.db, section)
    }

    pub fn teams(&self) -> Result<Vec<TeamInfo>> {
        sections::teams(&self.db)
    }

    pub fn car_stats(&self) -> Result<Vec<CarStat>> {
        sections::car_stats(&self.db)
    }

    /// What the career shows pictures of: every person's face, every team's logo and every country's flag.
    pub fn art_wanted(&self) -> Result<art::Wanted> {
        let mut wanted = art::wanted(&self.db)?;
        wanted.season_logos = self.dress.logos.clone();
        if let Ok(custom) = self.db.custom_teams() {
            wanted.season_logos.retain(|team, _| !custom.contains(team));
        }
        Ok(wanted)
    }

    /// The made-up faces the person `staff` can have, or nothing for a real person ([`face::Faces`]).
    pub fn faces(&self, staff: i64) -> Result<Option<face::Faces>> {
        face::of(&self.db, staff)
    }

    /// Gives the person `staff` one of [`Career::faces`].
    pub fn set_face(&mut self, staff: i64, face: &art::Face) -> Result<Vec<Change>> {
        self.write(|w| face::set(w, staff, face)).map(|(_, made)| made)
    }

    /// Runs `change` as one write, with the work the game does after it (see [`sections`]), and keeps the changes
    /// it made; gives what `change` returned and those changes. Nothing changes when it fails.
    pub fn write<T>(&mut self, change: impl FnOnce(&mut Writer) -> Result<T>) -> Result<(T, Vec<Change>)> {
        let before = self.db.bytes()?;
        let (out, made) = edit::write(&mut self.db, &self.links, |w| {
            let out = change(w)?;
            sections::after(w)?;
            Ok(out)
        })?;
        if let Some(first) = made.first() {
            let db =
                zstd::encode_all(before.as_slice(), 1).map_err(|e| Error::Other(format!("undo: {e}")))?;
            if self.undo.len() == UNDO_STEPS {
                self.undo.pop_front();
            }
            self.undo.push_back(Step {
                db,
                changes: self.changes.len(),
                edits: self.edits,
                label: first.label.clone(),
            });
        }
        self.changes.extend(made.iter().cloned());
        self.edits += usize::from(!made.is_empty());
        self.revision += u64::from(!made.is_empty());
        Ok((out, made))
    }

    /// Every row of every section with all the words of `text` in its label or cells (as a section's own search
    /// finds them), and every table with them in its name, in the editor's order; accents and case don't count.
    /// Stops at `limit` hits.
    pub fn search(&self, text: &str, limit: usize) -> Result<Vec<Hit>> {
        let terms = names::terms(text);
        if terms.is_empty() {
            return Ok(Vec::new());
        }
        let found = |name: &str| names::found(&names::folded(name), &terms);
        let mut hits = Vec::new();
        for s in sections::list() {
            let view = self.view(s.id)?;
            for r in view.rows.iter().filter(|r| r.matches(&terms)) {
                hits.push(Hit {
                    section: s.id.into(),
                    title: view.title.clone(),
                    row: Some(r.id),
                    label: r.label.clone(),
                });
            }
        }
        for t in self.db.tables()?.into_iter().filter(|t| found(&t.name)) {
            hits.push(Hit {
                section: t.name.clone(),
                title: "All tables".into(),
                row: None,
                label: t.name,
            });
        }
        hits.truncate(limit);
        Ok(hits)
    }

    /// Who holds every seat of every team, with their contract terms and race numbers.
    pub fn grid(&self) -> Result<grid::Grid> {
        grid::export(&self.db)
    }

    /// Puts a grid from [`Career::grid`] (this career's or another's) into this career as one write; gives what it
    /// left out, in words, and the changes.
    pub fn import_grid(&mut self, grid: &grid::Grid) -> Result<(Vec<String>, Vec<Change>)> {
        self.write(|w| grid::import(w, grid))
    }

    /// Makes the preset `id` (see [`presets`]) as one write; gives the changes.
    pub fn preset(&mut self, id: &str) -> Result<Vec<Change>> {
        let preset = presets::find(id).ok_or_else(|| Error::Other(format!("there is no preset {id}")))?;
        self.write(|w| {
            w.label(format!("Preset: {}", preset.title));
            (preset.run)(w)
        })
        .map(|(_, made)| made)
    }

    /// Applies `edits` together, or none of them; gives the changes made, the cells that moved with them included.
    pub fn apply(&mut self, edits: &[Edit]) -> Result<Vec<Change>> {
        self.write(|w| {
            for e in edits {
                w.label(format!("{} row {}: {}", e.table, e.rowid, e.column));
                w.set(e)?;
            }
            Ok(())
        })
        .map(|(_, made)| made)
    }

    /// Adds a row to a section, or to a list under a row of one (`section/list/row`): a copy of its row `from`, or
    /// a fresh one. Gives the new row's id and the changes.
    pub fn add_row(&mut self, section: &str, from: Option<i64>) -> Result<(i64, Vec<Change>)> {
        self.write(|w| sections::add_row(w, section, from))
    }

    /// Takes the row `row` away from a section, or from a list under a row of one (`section/list/row`).
    pub fn remove_row(&mut self, section: &str, row: i64) -> Result<Vec<Change>> {
        self.write(|w| sections::remove_row(w, section, row))
            .map(|(_, made)| made)
    }

    /// Why races can't be put on or taken off the current season's calendar now, or nothing when they can.
    pub fn calendar_locked(&self) -> Result<Option<String>> {
        calendar::locked(&self.db)
    }

    /// Why no round can be added to the current season, or nothing when one can ([`rounds::full`]).
    pub fn rounds_full(&self) -> Result<Option<String>> {
        rounds::full(&self.db.conn)
    }

    /// The tracks that can go on the current season's calendar, by name.
    pub fn addable_tracks(&self) -> Result<Vec<(i64, String)>> {
        calendar::addable(&self.db)
    }

    /// Puts `track` on the current season's calendar before its first race: on `day`, or on the free weekend
    /// nearest its usual one.
    pub fn add_race(&mut self, track: i64, day: Option<i64>) -> Result<Vec<Change>> {
        self.write(|w| calendar::add(w, track, day)).map(|(_, made)| made)
    }

    /// Takes the race `race` off the current season's calendar before its first race.
    pub fn remove_race(&mut self, race: i64) -> Result<Vec<Change>> {
        self.write(|w| calendar::remove(w, race)).map(|(_, made)| made)
    }

    /// The days of the current season a round can still go on ([`rounds::free_days`]).
    pub fn free_days(&self) -> Result<Vec<i64>> {
        rounds::free_days(&self.db.conn)
    }

    /// The weeks of the year no enabled template takes ([`rounds::free_weeks`]).
    pub fn free_weeks(&self) -> Result<Vec<i64>> {
        rounds::free_weeks(&self.db.conn)
    }

    /// Adds a round at `track` on `day` of the current season ([`rounds::add_round`]); a custom track of `customs` in
    /// that slot gets the slot's rows ready first. Gives the new round's `RaceID` and the changes.
    pub fn add_round(
        &mut self,
        track: i64,
        day: i64,
        customs: &[swap::Custom],
    ) -> Result<(i64, Vec<Change>)> {
        let custom = customs.iter().find(|c| c.slot == track);
        self.write(|w| {
            if let Some(c) = custom {
                super::tracks::prepare_save(&w.db().conn, &c.track)?;
            }
            w.label(format!("Calendar: round added on {}", names::date(day)));
            let race = rounds::add_round(&w.db().conn, track, day)?;
            w.db()
                .conn
                .execute(
                    "INSERT OR IGNORE INTO temp.added_rounds (RaceID) VALUES (?1)",
                    [race],
                )
                .map_err(db::sql)?;
            w.added("Races", race)?;
            Ok(race)
        })
    }

    /// Takes a round that hasn't started off the current season ([`rounds::remove_added_round`]).
    pub fn remove_round(&mut self, race: i64) -> Result<Vec<Change>> {
        self.write(|w| {
            w.label("Calendar: round taken off");
            rounds::removable(&w.db().conn, race)?;
            w.delete("Races", race)?;
            rounds::close_gap(&w.db().conn, race)
        })
        .map(|(_, made)| made)
    }

    /// Makes the career race `track` in `week` every season from the next one on ([`rounds::add_to_every_season`]); a
    /// custom track of `customs` in that slot gets the slot's rows ready first.
    pub fn add_to_every_season(
        &mut self,
        track: i64,
        week: i64,
        customs: &[swap::Custom],
    ) -> Result<Vec<Change>> {
        let custom = customs.iter().find(|c| c.slot == track);
        self.write(|w| {
            if let Some(c) = custom {
                super::tracks::prepare_save(&w.db().conn, &c.track)?;
            }
            w.label("Calendar: track added to every season");
            let before: (i64, i64) = w
                .db()
                .conn
                .query_row(
                    "SELECT Disabled, WeekOfYear FROM Races_Templates WHERE TrackID = ?1",
                    [track],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .map_err(|e| Error::Other(format!("career database: {e}")))?;
            rounds::add_to_every_season(&w.db().conn, track, week)?;
            for (column, was, now) in [("Disabled", before.0, 0), ("WeekOfYear", before.1, week)] {
                w.noted(
                    edit::Edit {
                        table: "Races_Templates".into(),
                        rowid: track,
                        column: column.into(),
                        value: db::Cell::Int(now),
                    },
                    db::Cell::Int(was),
                );
            }
            Ok(())
        })
        .map(|(_, made)| made)
    }

    /// Stops `track` racing every season ([`rounds::remove_from_every_season`]).
    pub fn remove_from_every_season(&mut self, track: i64) -> Result<Vec<Change>> {
        self.write(|w| {
            w.label("Calendar: track taken off every season");
            rounds::remove_from_every_season(&w.db().conn, track)?;
            w.noted(
                edit::Edit {
                    table: "Races_Templates".into(),
                    rowid: track,
                    column: "Disabled".into(),
                    value: db::Cell::Int(1),
                },
                db::Cell::Int(0),
            );
            Ok(())
        })
        .map(|(_, made)| made)
    }

    /// What the Calendar's Swap tracks area shows, with `customs` the custom tracks of the addons on.
    pub fn swap_offer(&self, customs: &[swap::Custom]) -> Result<swap::Offer> {
        swap::offer(&self.db, customs)
    }

    /// Puts `track` on the race `race` of the current season, which hasn't started: the race keeps its day and format
    /// and takes the track's weather, or trades tracks with the race at `track` when there is one. A custom track of
    /// `customs` in that slot gets the slot's rows ready first, as its addon does for a new career.
    pub fn swap_track(&mut self, race: i64, track: i64, customs: &[swap::Custom]) -> Result<Vec<Change>> {
        let custom = customs.iter().find(|c| c.slot == track);
        self.write(|w| {
            if let Some(c) = custom {
                super::tracks::prepare_save(&w.db().conn, &c.track)?;
            }
            calendar::swap(w, race, track, custom.map(|c| c.track.name.as_str()))
        })
        .map(|(_, made)| made)
    }

    /// Puts the stock track [`swap::back`] picks on each race of `races` that hasn't started this season, for a career
    /// that races a custom track whose addon is off; each race keeps its day and format.
    pub fn put_back(&mut self, races: &[i64]) -> Result<Vec<Change>> {
        self.write(|w| {
            let mut put = 0;
            for &race in races {
                if let Some((track, _)) = swap::back(w.db(), race)? {
                    calendar::swap(w, race, track, None)?;
                    put += 1;
                }
            }
            match put {
                0 => Err(Error::Other(
                    "no race of this season that hasn't started is on that track, or the season races every stock \
                     track"
                        .into(),
                )),
                _ => Ok(()),
            }
        })
        .map(|(_, made)| made)
    }

    /// Swaps the seats of `a` and `b`, two people of one kind and one series: each takes the other's team, seat, car
    /// number and race engineer pairing. When one of them has no seat, they take the other's, who becomes a free
    /// agent.
    pub fn swap_seats(&mut self, a: i64, b: i64) -> Result<Vec<Change>> {
        let (label, edits) = transfer::swap(&self.db, a, b)?;
        self.write(|w| {
            for e in &edits {
                w.label(format!("{label} ({}.{})", e.table, e.column));
                w.set(e)?;
            }
            Ok(())
        })
        .map(|(_, made)| made)
    }

    /// Sets the cell `at` from text a player typed, read the way a field of `kind` reads; `label` names the change.
    pub fn set_cell(&mut self, at: &CellRef, kind: Kind, text: &str, label: &str) -> Result<Vec<Change>> {
        let e = self.parse_cell(at, kind, text)?;
        self.write(|w| {
            w.label(label);
            w.set(&e)
        })
        .map(|(_, made)| made)
    }

    fn parse_cell(&self, at: &CellRef, kind: Kind, text: &str) -> Result<Edit> {
        let columns = self.db.columns(&at.table)?;
        let column = columns
            .iter()
            .find(|c| c.name == at.column)
            .ok_or_else(|| Error::Other(format!("{} has no column {}", at.table, at.column)))?;
        Ok(Edit {
            table: at.table.clone(),
            rowid: at.rowid,
            column: at.column.clone(),
            value: edit::parse(column, edit::rule(&at.table, &at.column), kind.hint(), text)?,
        })
    }

    /// Sets a field of a section's row from typed text: `field` is the field's key, `row` the row's id.
    pub fn set_field(&mut self, section: &str, row: i64, field: &str, text: &str) -> Result<Vec<Change>> {
        self.set_rows(section, &[row], field, text)
    }

    /// Sets one field of several rows of a section to the same typed text, as one change: every row takes it or
    /// none does.
    pub fn set_rows(&mut self, section: &str, rows: &[i64], field: &str, text: &str) -> Result<Vec<Change>> {
        let view = self.view(section)?;
        let i = view
            .field(field)
            .ok_or_else(|| Error::Other(format!("{} has no field {field}", view.title)))?;
        let f = &view.fields[i];
        let set = sections::setter(&self.db, section, field)?;
        let mut edits = Vec::with_capacity(rows.len());
        for &row in rows {
            let at_row = view
                .rows
                .iter()
                .position(|r| r.id == row)
                .ok_or_else(|| Error::Other(format!("{} has no row {row}", view.title)))?;
            let r = &view.rows[at_row];
            let at = r.cells[i]
                .target
                .clone()
                .ok_or_else(|| Error::Other(format!("{}: {} can't be changed here", r.label, f.label)))?;
            let label = format!("{}: {}", r.label, f.label);
            if set.is_some() {
                edits.push((label, row, None));
                continue;
            }
            let text = match (view.choices(at_row, i), f.kind) {
                (Some(choices), Kind::Choice) => choices
                    .iter()
                    .find(|(_, l)| l.eq_ignore_ascii_case(text.trim()))
                    .map(|(id, _)| id.to_string())
                    .or_else(|| {
                        let n: i64 = text.trim().parse().ok()?;
                        choices.iter().any(|(id, _)| *id == n).then(|| n.to_string())
                    })
                    .ok_or_else(|| {
                        let some: Vec<&str> = choices.iter().take(8).map(|(_, l)| l.as_str()).collect();
                        Error::Other(format!("{}: {text:?} is not one of {}", f.label, some.join(", ")))
                    })?,
                _ => text.to_owned(),
            };
            edits.push((label, row, Some(self.parse_cell(&at, f.kind, &text)?)));
        }
        self.write(|w| {
            for (label, row, e) in &edits {
                w.label(label.as_str());
                match e {
                    Some(e) => w.set(e)?,
                    None => set.map_or(Ok(()), |set| set(w, *row, text))?,
                }
            }
            Ok(())
        })
        .map(|(_, made)| made)
    }

    /// Moves the score of the Car performance row `row` `by` points, or with `whole_part` the score of every stat of
    /// its part on that car, as one change; each stops at its limit ([`sections::stepped`]) and its figure moves with
    /// it. Nothing changes when every score is at its limit.
    pub fn step_score(&mut self, row: i64, whole_part: bool, by: f64) -> Result<Vec<Change>> {
        let view = self.view("car")?;
        let at = view
            .rows
            .iter()
            .position(|r| r.id == row)
            .ok_or_else(|| Error::Other(format!("{} has no row {row}", view.title)))?;
        let score = view
            .field("value")
            .ok_or_else(|| Error::Other(format!("{} has no score", view.title)))?;
        let (rows, label) = match whole_part {
            true => {
                let name = |key| {
                    view.field(key)
                        .map_or("", |f| view.rows[at].cells[f].text.as_str())
                };
                let label = format!("{} {}: {}", name("team"), name("part"), view.fields[score].label);
                (sections::part_rows(&view, at), Some(label))
            }
            false => (at..at + 1, None),
        };
        let edits: Vec<(String, Edit)> = view.rows[rows]
            .iter()
            .filter_map(|r| {
                let cell = &r.cells[score];
                let (at, old) = (cell.target.as_ref()?, cell.value.real()?);
                let new = sections::stepped(old, by);
                let label = label
                    .clone()
                    .unwrap_or_else(|| format!("{}: {}", r.label, view.fields[score].label));
                (new != old).then(|| {
                    let edit = Edit {
                        table: at.table.clone(),
                        rowid: at.rowid,
                        column: at.column.clone(),
                        value: Cell::Real(new),
                    };
                    (label, edit)
                })
            })
            .collect();
        self.write(|w| {
            for (label, e) in &edits {
                w.label(label.as_str());
                w.set(e)?;
            }
            Ok(())
        })
        .map(|(_, made)| made)
    }

    /// Sets a cell of any table from typed text.
    pub fn set_raw(&mut self, table: &str, rowid: i64, column: &str, text: &str) -> Result<Vec<Change>> {
        let table = self.db.table_name(table)?;
        let columns = self.db.columns(&table)?;
        let col = columns
            .iter()
            .find(|c| c.name.eq_ignore_ascii_case(column))
            .ok_or_else(|| Error::Other(format!("{table} has no column {column}")))?;
        let at = CellRef {
            table: table.clone(),
            rowid,
            column: col.name.clone(),
        };
        let label = format!("{table} row {rowid}: {}", col.name);
        self.set_cell(&at, Kind::Text, text, &label)
    }

    /// Every difference between this career's database and another's, this one's values first (see
    /// [`compare::compare`]): `other` is a save, or a SQLite file such as one [`Career::export`] wrote. Stops at
    /// `limit`.
    pub fn compare(&self, other: &Path, limit: usize) -> Result<Vec<compare::Diff>> {
        let bytes = std::fs::read(other).map_err(io_err(other))?;
        let theirs = match bytes.starts_with(b"SQLite format 3\0") {
            true => Db::open(&bytes)?,
            false => Db::open(&saves::read(other)?.db)?,
        };
        compare::compare(&self.db, &theirs, limit)
    }

    /// The label of the write [`Career::undo`] would take back.
    pub fn undoable(&self) -> Option<&str> {
        self.undo.back().map(|s| s.label.as_str())
    }

    /// Takes back the last write, putting the database and the change list back as they were before it; gives its
    /// label. The last [`UNDO_STEPS`] writes since the save was opened, last written, discarded or imported can be
    /// taken back.
    pub fn undo(&mut self) -> Result<Option<String>> {
        let Some(step) = self.undo.back() else {
            return Ok(None);
        };
        let bytes = zstd::decode_all(step.db.as_slice()).map_err(|e| Error::Other(format!("undo: {e}")))?;
        self.db = self.named(Db::open(&bytes)?)?;
        let step = self.undo.pop_back().expect("checked above");
        self.changes.truncate(step.changes);
        self.edits = step.edits;
        self.revision += 1;
        Ok(Some(step.label))
    }

    /// Throws away every change since the save was opened or last written.
    pub fn discard(&mut self) -> Result<()> {
        self.db = self.named(Db::open(&self.save.db)?)?;
        self.undo.clear();
        self.changes.clear();
        self.edits = 0;
        self.replaced = false;
        self.revision += 1;
        Ok(())
    }

    /// Writes the database out as a plain SQLite file.
    pub fn export(&self, to: &Path) -> Result<()> {
        let bytes = self.db.bytes()?;
        std::fs::write(to, bytes).map_err(io_err(to))
    }

    /// Takes the whole database from a SQLite file, such as one [`Career::export`] wrote and another tool changed.
    pub fn import(&mut self, from: &Path) -> Result<()> {
        let bytes = std::fs::read(from).map_err(io_err(from))?;
        if !bytes.starts_with(b"SQLite format 3\0") {
            return Err(Error::Other(format!(
                "{} is not a SQLite database",
                from.display()
            )));
        }
        let db = Db::open(&bytes)?;
        for table in ["Player", "Player_State", "Staff_BasicData", "Races"] {
            db.table_name(table).map_err(|_| {
                Error::Other(format!(
                    "{} is not an F1 Manager 2024 career database (it has no {table} table)",
                    from.display()
                ))
            })?;
        }
        self.links = db.broken_links()?;
        self.db = self.named(db)?;
        self.undo.clear();
        self.changes.clear();
        self.edits = 0;
        self.replaced = true;
        self.revision += 1;
        Ok(())
    }

    /// Writes the save back with the edited database, after copying the file it replaces into the data folder
    /// `root`'s backups; gives the backup's path. The load screen's description is brought up to date with the
    /// database: the date, the team, the manager's name and the next race.
    pub fn save(&mut self, root: &Path) -> Result<Option<PathBuf>> {
        self.save_in(root, &mut None)
    }

    /// [`Career::save`] for an editing session that writes many times: the file is copied into the backups only when
    /// `session` holds no backup yet, and the copy's path is kept there, so the backups hold the save as the session
    /// found it and not one copy for each write. Gives the backup this write made.
    pub fn save_in(&mut self, root: &Path, session: &mut Option<PathBuf>) -> Result<Option<PathBuf>> {
        if !self.dirty() {
            return Ok(None);
        }
        let mut save = self.save.clone();
        save.db = self.db.bytes()?;
        describe(&self.db, &mut save)?;
        let backup = match session {
            Some(_) => {
                saves::write_kept(&self.path, &save)?;
                None
            }
            None => {
                let made = saves::write(root, &self.path, &save)?;
                session.clone_from(&made);
                made
            }
        };
        self.save = save;
        self.undo.clear();
        self.changes.clear();
        self.edits = 0;
        self.replaced = false;
        Ok(backup)
    }
}

/// Brings the save's `MetaData` up to date with its database: the manager, the team, the day and the next race, for
/// the load screen, and no race weekend when the database surely has none open.
pub fn describe(db: &Db, save: &mut Save) -> Result<()> {
    let one = |q: &str| -> Result<Option<Cell>> {
        match db.conn.query_row(q, [], |r| r.get_ref(0).map(Cell::of)) {
            Ok(c) => Ok(Some(c)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(db::sql(e)),
        }
    };
    let next = "SELECT r.TrackID, (SELECT count(*) FROM Races r2 WHERE r2.SeasonID = r.SeasonID AND r2.Day <= r.Day) \
                FROM Races r WHERE r.SeasonID = (SELECT CurrentSeason FROM Player_State) AND r.State <> 2 \
                ORDER BY r.Day LIMIT 1";
    let mut set_text = |field: &str, v: Option<Cell>| {
        if let Some(Cell::Text(t)) = v {
            save.set_meta(field, Value::Str(Text::new(t)));
        }
    };
    set_text("FirstName", one("SELECT FirstName FROM Player")?);
    set_text("LastName", one("SELECT LastName FROM Player")?);
    set_text(
        "Team",
        one("SELECT t.TeamNameLocKey FROM Player p JOIN Teams t ON t.TeamID = p.TeamID")?,
    );
    let small = |v: Option<Cell>| {
        v.and_then(|c| c.int())
            .and_then(|i| i8::try_from(i).ok())
            .map(Value::Int8)
    };
    if let Some(v) = one("SELECT Day FROM Player_State")?.and_then(|c| c.int()) {
        save.set_meta("Day", Value::Int64(v));
    }
    if let Some(v) = small(one("SELECT TeamID FROM Player")?) {
        save.set_meta("TeamID", v);
    }
    if let Some(v) = small(one(
        "SELECT count(*) FROM Races WHERE SeasonID = (SELECT CurrentSeason FROM Player_State)",
    )?) {
        save.set_meta("RacesInSeason", v);
    }
    if let Ok((track, round)) = db
        .conn
        .query_row(next, [], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))
    {
        if let Ok(t) = i8::try_from(track) {
            save.set_meta("TrackID", Value::Int8(t));
        }
        if let Ok(r) = i8::try_from(round) {
            save.set_meta("CurrentRace", Value::Int8(r));
        }
    }
    if no_weekend_open(db) {
        save.clear_race_meta();
    }
    Ok(())
}

/// Whether the database surely has no race weekend open: it holds the game's table of the open one, without a row.
pub(crate) fn no_weekend_open(db: &Db) -> bool {
    db.conn
        .query_row("SELECT count(*) FROM Save_Weekend", [], |r| r.get::<_, i64>(0))
        .is_ok_and(|open| open == 0)
}
