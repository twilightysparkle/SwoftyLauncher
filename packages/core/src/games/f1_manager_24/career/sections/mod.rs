//! The editor's sections: each a query over the tables behind it, with every editable cell traced back to the row
//! and column it came from. Each domain (people, teams, the calendar, ...) lives in a file of its own here and gives
//! its sections, and the work to redo after a write, as a [`Domain`]; [`DOMAINS`] collects them in the editor's
//! order.
//!
//! A section can also add and remove rows ([`Adds`], [`Removes`]) and have child lists under each row ([`Child`]),
//! such as a driver's traits; a child list is a section of its own, named `{section}/{child}/{row}`. An edit appears
//! in the launcher only once a box run has shown the game takes it: fields are unproven until a [`Builder`] marks
//! them [`Builder::proven`], and added and removed rows until the spec sets `rows_proven`.

mod ai;
mod calendar;
mod car;
mod career;
mod history;
mod people;
mod race;
mod regulations;
mod results;
mod teams;

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use rusqlite::params_from_iter;
use serde::Serialize;

pub use car::{CarStat, SCORE_MAX, car_stats, part_rows, stepped};
pub use teams::{TeamInfo, teams};

use super::db::{Cell, Db, quote, sql};
use super::edit::{Hint, Writer};
use super::names;
use crate::{Error, Result};

/// Every domain's sections and work after a write, in the editor's order.
const DOMAINS: &[Domain] = &[
    career::DOMAIN,
    people::DOMAIN,
    teams::DOMAIN,
    history::DOMAIN,
    ai::DOMAIN,
    car::DOMAIN,
    calendar::DOMAIN,
    results::DOMAIN,
    regulations::DOMAIN,
    race::DOMAIN,
];

/// The game's present day, for ages.
const TODAY: &str = "(SELECT Day FROM Player_State LIMIT 1)";
/// A team's name as the game shows it, for a query with the team as `t`: a custom team's own name, or the key of
/// the name the game shows for its other teams, which a label reads as that name.
pub(super) const TEAM_NAME: &str = "(CASE WHEN t.IsCustomTeam = 1 AND t.TeamName <> 'CustomTeam' THEN t.TeamName ELSE \
     COALESCE((SELECT n.Name FROM temp.team_names n WHERE n.Key = t.TeamNameLocKey), t.TeamNameLocKey) END)";
const TEAMS: Choices = Choices::of(
    "SELECT TeamID, CASE WHEN IsCustomTeam = 1 AND TeamName <> 'CustomTeam' THEN TeamName ELSE \
     COALESCE((SELECT n.Name FROM temp.team_names n WHERE n.Key = TeamNameLocKey), TeamNameLocKey) END \
     FROM Teams ORDER BY Formula, TeamID",
    Label::Plain,
);
const COUNTRIES: Choices = Choices::of(
    "SELECT CountryID, EnumName FROM Countries ORDER BY EnumName",
    Label::Spaced,
);
const SERIES: Choices = Choices::of(
    "SELECT 1, 'Formula 1' UNION ALL SELECT 2, 'Formula 2' UNION ALL SELECT 3, 'Formula 3'",
    Label::Plain,
);

/// A domain's part of the editor: its sections and what to redo after a write.
struct Domain {
    sections: &'static [Section],
    after: &'static [After],
}

/// A section of the editor: its id, its title, the sidebar group it sits under, and its query, built from the
/// database and its id.
pub struct Section {
    pub id: &'static str,
    pub title: &'static str,
    pub group: &'static str,
    spec: fn(&Db, &str) -> Result<Spec>,
}

impl Section {
    const fn of(
        id: &'static str,
        title: &'static str,
        group: &'static str,
        spec: fn(&Db, &str) -> Result<Spec>,
    ) -> Self {
        Self {
            id,
            title,
            group,
            spec,
        }
    }
}

/// Work the game does after a change, redone after a write: `run` goes once after any write that changed a row of
/// one of `tables`, in the same transaction, and its own changes are part of the write. Hooks run in the order of
/// [`DOMAINS`], each at most once.
struct After {
    tables: &'static [&'static str],
    run: fn(&mut Writer) -> Result<()>,
}

/// Every section, in the editor's order.
pub fn list() -> impl Iterator<Item = &'static Section> {
    DOMAINS.iter().flat_map(|d| d.sections.iter())
}

/// The section's title without reading its rows.
pub fn title(id: &str) -> &'static str {
    list().find(|s| s.id == id).map_or("", |s| s.title)
}

/// Redoes the work the game would do after the changes `w` made so far.
pub(super) fn after(w: &mut Writer) -> Result<()> {
    for a in DOMAINS.iter().flat_map(|d| d.after.iter()) {
        let touched = w
            .changes()
            .iter()
            .any(|c| a.tables.iter().any(|t| t.eq_ignore_ascii_case(&c.edit.table)));
        if touched {
            (a.run)(w)?;
        }
    }
    Ok(())
}

/// A field's kind: how its value reads and how a typed value is taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Text,
    Name,
    Int,
    Real,
    Money,
    /// A game day, shown as a date.
    Day,
    /// Whole years since a day, worked out from it.
    Age,
    Bool,
    Choice,
    Percent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Label {
    Plain,
    Spaced,
}

/// The values a choice field takes, from a query of (value, label); `by` names the field of the same row whose
/// value the query takes as `?1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Choices {
    sql: &'static str,
    label: Label,
    by: Option<&'static str>,
}

impl Choices {
    const fn of(sql: &'static str, label: Label) -> Self {
        Self { sql, label, by: None }
    }
}

/// The table cell a field edits, through the rowid the section's query selects for its table's alias.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Target {
    alias: String,
    table: &'static str,
    column: &'static str,
}

/// Code that writes a field whose value is spread over rows a single cell edit can't reach: it takes the row's id
/// and the text typed.
type Set = fn(&mut Writer, i64, &str) -> Result<()>;

#[derive(Clone)]
struct Field {
    key: String,
    label: String,
    kind: Kind,
    expr: String,
    target: Option<Target>,
    /// For a field written by code, the table it lives in and the code.
    set: Option<(&'static str, Set)>,
    choices: Option<Choices>,
    /// An expression over the row that makes this field read-only when true.
    lock: Option<&'static str>,
    /// Whether a box run has shown the game takes an edit of this field.
    proven: bool,
}

/// How a section makes a new row.
#[derive(Clone, Copy)]
enum Adds {
    /// A row of `table`, whose rowid is the section's row id: `parent`, a column, takes the parent row's id in a
    /// child list, and a fresh row's `values` (column, SQL expression, with the parent's id as `?1`) are worked out
    /// first. A copy of a row takes its columns instead.
    Row {
        table: &'static str,
        parent: Option<&'static str>,
        values: &'static [(&'static str, &'static str)],
    },
    /// Rows made by code, which gives the new row's id in the section.
    With(fn(&mut Writer, &New) -> Result<i64>),
}

/// How a section takes a row away.
#[derive(Clone, Copy)]
enum Removes {
    /// The row of `table` whose rowid is the section's row id.
    Row { table: &'static str },
    /// Rows taken away by code, given the section's row id.
    With(fn(&mut Writer, i64) -> Result<()>),
}

/// What a new row starts from: the section it goes in (its path, for a child list), the section row it copies,
/// and the row of the parent section a child list hangs under.
pub(super) struct New {
    pub section: String,
    pub from: Option<i64>,
    pub parent: Option<i64>,
}

/// A list of rows under each row of a section, such as a driver's traits: `spec` builds its query for one parent
/// row's id.
#[derive(Clone, Copy)]
struct Child {
    key: &'static str,
    title: &'static str,
    spec: fn(&Db, i64) -> Result<Spec>,
}

/// A section's query: an id and a label for each row, a lock that makes a row read-only (and keeps it from being
/// removed), and its fields; and how rows are added and removed, and the child lists under each row.
#[derive(Default)]
struct Spec {
    /// Set from the section's list, not by a spec.
    title: String,
    row_id: &'static str,
    row_label: String,
    locked: &'static str,
    from: String,
    fields: Vec<Field>,
    adds: Option<Adds>,
    removes: Option<Removes>,
    /// Whether a box run has shown the game takes rows added and removed here.
    rows_proven: bool,
    children: Vec<Child>,
    /// The parent row's id, for a child list.
    parent: Option<i64>,
}

impl Spec {
    fn locked(&self) -> &str {
        match self.locked.is_empty() {
            true => "0",
            false => self.locked,
        }
    }
}

/// A cell's place in the database, which an edit names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CellRef {
    pub table: String,
    pub rowid: i64,
    pub column: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FieldView {
    pub key: String,
    pub label: String,
    pub kind: Kind,
    pub editable: bool,
    /// Whether a box run has shown the game takes an edit of this field; the launcher offers it only then.
    pub proven: bool,
    /// The values a choice field takes in every row, as (value, label).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub choices: Option<Vec<(i64, String)>>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CellView {
    pub value: Cell,
    pub text: String,
    /// Where an edit of the cell goes; None for a cell that can't change.
    pub target: Option<CellRef>,
    /// The values a choice cell takes when they depend on its row, as (value, label).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub choices: Option<Vec<(i64, String)>>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RowView {
    pub id: i64,
    pub label: String,
    pub cells: Vec<CellView>,
}

impl RowView {
    /// Whether the row has every word of a search ([`names::terms`]) in its label or its cells; any row matches no
    /// words.
    pub fn matches(&self, terms: &[String]) -> bool {
        terms.is_empty() || names::found(&self.hay(), terms)
    }

    /// The row's label and cells as one folded text, the text a search looks through.
    pub fn hay(&self) -> String {
        let mut hay = names::folded(&self.label);
        for c in &self.cells {
            hay.push('\n');
            hay.push_str(&names::folded(&c.text));
        }
        hay
    }
}

/// What a section can do to its rows beyond their cells: add one, remove one, and whether a box run has shown the
/// game takes both (the launcher offers them only then).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct RowOps {
    pub add: bool,
    pub remove: bool,
    pub proven: bool,
}

/// A child list under each row of a section: open one with the section id `{section}/{key}/{row id}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChildView {
    pub key: String,
    pub title: String,
}

/// A section's rows as the editor shows them.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct View {
    pub id: String,
    pub title: String,
    pub fields: Vec<FieldView>,
    pub rows: Vec<RowView>,
    pub row_ops: RowOps,
    pub children: Vec<ChildView>,
}

impl View {
    pub fn field(&self, key: &str) -> Option<usize> {
        self.fields.iter().position(|f| f.key.eq_ignore_ascii_case(key))
    }

    pub fn row(&self, id: i64) -> Option<&RowView> {
        self.rows.iter().find(|r| r.id == id)
    }

    /// The values the choice cell in row `row` (an index) of field `field` (an index) takes.
    pub fn choices(&self, row: usize, field: usize) -> Option<&[(i64, String)]> {
        let cell = self.rows.get(row)?.cells.get(field)?;
        cell.choices
            .as_deref()
            .or(self.fields.get(field)?.choices.as_deref())
    }
}

impl Kind {
    /// How a typed value for a field of this kind reads.
    pub fn hint(self) -> Hint {
        match self {
            Kind::Name => Hint::Name,
            Kind::Day => Hint::Day,
            Kind::Bool => Hint::Bool,
            Kind::Percent => Hint::Percent,
            _ => Hint::Plain,
        }
    }
}

/// A section's fields, in order. Fields are unproven until [`Builder::proven`]: the launcher doesn't offer an
/// unproven edit, which the CLI and the raw tables still make for box runs.
struct Builder {
    fields: Vec<Field>,
    proven: bool,
}

impl Builder {
    fn new() -> Self {
        Self {
            fields: Vec::new(),
            proven: false,
        }
    }

    /// The fields that follow edit what a box run has shown the game takes.
    fn proven(mut self) -> Self {
        self.proven = true;
        self
    }

    fn show(mut self, key: &str, label: &str, kind: Kind, expr: &str) -> Self {
        self.fields.push(Field {
            key: key.into(),
            label: label.into(),
            kind,
            expr: expr.into(),
            target: None,
            set: None,
            choices: None,
            lock: None,
            proven: self.proven,
        });
        self
    }

    /// A field that `set` writes, shown by `expr`; `table` is where its value lives.
    fn edit_with(
        mut self,
        key: &str,
        label: &str,
        kind: Kind,
        expr: &str,
        table: &'static str,
        set: Set,
    ) -> Self {
        self = self.show(key, label, kind, expr);
        if let Some(f) = self.fields.last_mut() {
            f.set = Some((table, set));
        }
        self
    }

    fn edit(
        mut self,
        key: &str,
        label: &str,
        kind: Kind,
        alias: &str,
        table: &'static str,
        column: &'static str,
    ) -> Self {
        self.fields.push(Field {
            key: key.into(),
            label: label.into(),
            kind,
            expr: format!("{alias}.{}", quote(column)),
            target: Some(Target {
                alias: alias.into(),
                table,
                column,
            }),
            set: None,
            choices: None,
            lock: None,
            proven: self.proven,
        });
        self
    }

    fn choose(mut self, choices: Choices) -> Self {
        if let Some(f) = self.fields.last_mut() {
            f.kind = Kind::Choice;
            f.choices = Some(choices);
        }
        self
    }

    fn locked_when(mut self, lock: &'static str) -> Self {
        if let Some(f) = self.fields.last_mut() {
            f.lock = Some(lock);
        }
        self
    }
}

/// The query of the section `id`: a section's id, or `{section}/{child}/{row id}` for a child list.
fn spec(db: &Db, id: &str) -> Result<Spec> {
    let mut parts = id.split('/');
    let top = parts.next().unwrap_or_default();
    let section = list()
        .find(|s| s.id == top)
        .ok_or_else(|| Error::Other(format!("the editor has no section {top}")))?;
    let mut s = (section.spec)(db, section.id)?;
    s.title = section.title.into();
    match (parts.next(), parts.next(), parts.next()) {
        (None, ..) => Ok(s),
        (Some(key), Some(row), None) => {
            let child = s
                .children
                .iter()
                .find(|c| c.key == key)
                .ok_or_else(|| Error::Other(format!("{} has no list {key}", s.title)))?;
            let parent: i64 = row
                .parse()
                .map_err(|_| Error::Other(format!("{row} is not a row id of {}", s.title)))?;
            let mut c = (child.spec)(db, parent)?;
            c.title = child.title.into();
            c.parent = Some(parent);
            Ok(c)
        }
        _ => Err(Error::Other(format!(
            "{id} is not a section: a list under a row is section/list/row"
        ))),
    }
}

/// The code that writes the field `key` of the section `id`, for a field written by code.
pub(super) fn setter(db: &Db, id: &str, key: &str) -> Result<Option<Set>> {
    Ok(spec(db, id)?
        .fields
        .iter()
        .find(|f| f.key == key)
        .and_then(|f| f.set.map(|(_, set)| set)))
}

/// The parameters of a section's query: the parent row's id as `?1` when the query takes it.
fn parent_param(stmt: &rusqlite::Statement, parent: Option<i64>) -> Vec<rusqlite::types::Value> {
    match stmt.parameter_count() {
        0 => Vec::new(),
        _ => vec![parent.map_or(rusqlite::types::Value::Null, Into::into)],
    }
}

/// The label and lock of the row `row` of a section, or nothing when it has no such row.
fn row_of(db: &Db, s: &Spec, row: i64) -> Result<Option<(String, bool)>> {
    let query = format!(
        "SELECT row_label, row_locked FROM (SELECT {} AS row_id, {} AS row_label, {} AS row_locked {}) \
         WHERE row_id = ?2",
        s.row_id,
        s.row_label,
        s.locked(),
        s.from
    );
    let params = [
        s.parent.map_or(rusqlite::types::Value::Null, Into::into),
        row.into(),
    ];
    match db.conn.query_row(&query, params_from_iter(params), |r| {
        Ok((
            r.get_ref(0).map(Cell::of)?.text(),
            r.get::<_, Option<i64>>(1)?.unwrap_or_default() != 0,
        ))
    }) {
        Ok((label, locked)) => Ok(Some((row_label(&label), locked))),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(e) => Err(sql(e)),
    }
}

/// Adds a row to the section `id` (a child list's included): a copy of its row `from`, or a fresh one. Gives the
/// new row's id.
pub(super) fn add_row(w: &mut Writer, id: &str, from: Option<i64>) -> Result<i64> {
    let s = spec(w.db(), id)?;
    let adds = s
        .adds
        .ok_or_else(|| Error::Other(format!("rows can't be added to {}", s.title)))?;
    let label = match from {
        Some(from) => match row_of(w.db(), &s, from)? {
            Some((label, _)) => format!("{}: copy of {label}", s.title),
            None => return Err(Error::Other(format!("{} has no row {from}", s.title))),
        },
        None => format!("{}: new row", s.title),
    };
    w.label(label);
    let new = New {
        section: id.to_string(),
        from,
        parent: s.parent,
    };
    match adds {
        Adds::With(make) => make(w, &new),
        Adds::Row {
            table,
            parent,
            values,
        } => {
            let mut set: Vec<(&str, Cell)> = Vec::new();
            if let (Some(column), Some(p)) = (parent, new.parent) {
                set.push((column, Cell::Int(p)));
            }
            if let Some(from) = new.from {
                return w.copy(table, from, &set);
            }
            if !values.is_empty() {
                let exprs: Vec<&str> = values.iter().map(|(_, e)| *e).collect();
                let cells: Vec<Cell> = w
                    .db()
                    .conn
                    .prepare(&format!("SELECT {}", exprs.join(", ")))
                    .and_then(|mut stmt| {
                        let params = parent_param(&stmt, new.parent);
                        stmt.query_row(params_from_iter(params), |r| {
                            (0..values.len()).map(|i| r.get_ref(i).map(Cell::of)).collect()
                        })
                    })
                    .map_err(sql)?;
                set.extend(values.iter().map(|(c, _)| *c).zip(cells));
            }
            w.insert(table, &set)
        }
    }
}

/// Takes the row `row` away from the section `id` (a child list's included), unless the section locks it.
pub(super) fn remove_row(w: &mut Writer, id: &str, row: i64) -> Result<()> {
    let s = spec(w.db(), id)?;
    let removes = s
        .removes
        .ok_or_else(|| Error::Other(format!("rows can't be removed from {}", s.title)))?;
    let (label, locked) =
        row_of(w.db(), &s, row)?.ok_or_else(|| Error::Other(format!("{} has no row {row}", s.title)))?;
    if locked {
        return Err(Error::Other(format!("{}: {label} can't change", s.title)));
    }
    w.label(format!("{}: {label} removed", s.title));
    match removes {
        Removes::Row { table } => w.delete(table, row),
        Removes::With(take) => take(w, row),
    }
}

/// A row's label from its query: parts split by the unit separator (`char(31)`), each a name key read as its
/// name.
fn row_label(raw: &str) -> String {
    raw.split('\u{1f}').map(label_part).collect::<Vec<_>>().join(" ")
}

/// A part of a row's label: a name key read as its name, spaced out when it starts with the record separator
/// (`char(30)` in a section's label query), as for a track's or a part's key.
fn label_part(part: &str) -> String {
    match part.strip_prefix('\u{1e}') {
        Some(key) => names::spaced(&names::pretty(key)),
        None => names::pretty(part),
    }
}

fn label_text(label: Label, raw: &str) -> String {
    let p = names::pretty(raw);
    match label {
        Label::Plain => p,
        Label::Spaced => names::spaced(&p),
    }
}

fn load_choices(db: &Db, c: &Choices, by: Option<&Cell>) -> Result<Vec<(i64, String)>> {
    let params: Vec<rusqlite::types::Value> = by.map(Cell::sql).into_iter().collect();
    db.conn
        .prepare(c.sql)
        .and_then(|mut s| {
            s.query_map(params_from_iter(&params), |r| {
                let label = r.get_ref(1).map(Cell::of)?.text();
                Ok((r.get::<_, i64>(0)?, label))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()
        })
        .map(|v| {
            v.into_iter()
                .map(|(id, l)| (id, label_text(c.label, &l)))
                .collect()
        })
        .map_err(sql)
}

fn show(kind: Kind, value: &Cell, today: i64, choices: Option<&[(i64, String)]>) -> String {
    match (kind, value) {
        (_, Cell::Null) => String::new(),
        (Kind::Name, Cell::Text(t)) => names::pretty(t),
        (Kind::Day, v) => v.int().map(names::date).unwrap_or_else(|| v.text()),
        (Kind::Age, v) => v
            .int()
            .map(|d| names::age(d, today).to_string())
            .unwrap_or_default(),
        (Kind::Bool, v) => match v.int() {
            Some(0) => "No".into(),
            Some(_) => "Yes".into(),
            None => v.text(),
        },
        (Kind::Money, v) => v.int().map(money).unwrap_or_else(|| v.text()),
        (Kind::Percent, v) => v
            .real()
            .map(|r| format!("{:.1}%", r * 100.0))
            .unwrap_or_else(|| v.text()),
        (Kind::Real, v) => v.real().map(decimal).unwrap_or_else(|| v.text()),
        (Kind::Choice, v) => v
            .int()
            .and_then(|i| choices?.iter().find(|(id, _)| *id == i).map(|(_, l)| l.clone()))
            .unwrap_or_else(|| v.text()),
        (_, v) => v.text(),
    }
}

/// A measure with one decimal, or two below 10 when the second tells values apart: `19.3`, `24.0`, `3.85`, `0.0`.
fn decimal(r: f64) -> String {
    let two = format!("{r:.2}");
    match r.abs() < 10.0 && !two.ends_with('0') {
        true => two,
        false => format!("{r:.1}"),
    }
}

/// `$1,234,567`.
pub fn money(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    format!("{}${out}", if n < 0 { "-" } else { "" })
}

/// The rows of the section `id`: a section's id, or `{section}/{child}/{row id}` for a child list.
pub fn view(db: &Db, id: &str) -> Result<View> {
    let s = spec(db, id)?;
    let mut aliases: Vec<&str> = s
        .fields
        .iter()
        .filter_map(|f| f.target.as_ref().map(|t| t.alias.as_str()))
        .collect();
    aliases.sort_unstable();
    aliases.dedup();
    let mut cols = vec![
        format!("{} AS row_id", s.row_id),
        format!("{} AS row_label", s.row_label),
        format!("{} AS row_locked", s.locked()),
        format!("{TODAY} AS row_today"),
    ];
    cols.extend(aliases.iter().map(|a| format!("{a}.rowid AS \"{a}#rowid\"")));
    cols.extend(
        s.fields
            .iter()
            .map(|f| format!("{} AS {}", f.expr, quote(&f.key))),
    );
    let locks: Vec<usize> = (0..s.fields.len())
        .filter(|&i| s.fields[i].lock.is_some())
        .collect();
    cols.extend(locks.iter().map(|&i| {
        format!(
            "{} AS \"{}#locked\"",
            s.fields[i].lock.unwrap_or("0"),
            s.fields[i].key
        )
    }));
    let query = format!("SELECT {} {}", cols.join(", "), s.from);
    let fixed: Vec<Option<Vec<(i64, String)>>> = s
        .fields
        .iter()
        .map(|f| match f.choices {
            Some(c) if c.by.is_none() => load_choices(db, &c, None).map(Some),
            _ => Ok(None),
        })
        .collect::<Result<_>>()?;
    let mut by_cache: HashMap<(usize, i64), Vec<(i64, String)>> = HashMap::new();
    let mut stmt = db.conn.prepare(&query).map_err(sql)?;
    let params = parent_param(&stmt, s.parent);
    let n_alias = aliases.len();
    let n_fields = s.fields.len();
    type Raw = (i64, String, bool, i64, Vec<Option<i64>>, Vec<Cell>, Vec<bool>);
    let raw: Vec<Raw> = stmt
        .query_map(params_from_iter(params), |r| {
            let label_cells: Vec<Cell> = (0..n_fields)
                .map(|i| r.get_ref(4 + n_alias + i).map(Cell::of))
                .collect::<rusqlite::Result<_>>()?;
            let mut locked = vec![false; n_fields];
            for (j, &i) in locks.iter().enumerate() {
                locked[i] = r
                    .get::<_, Option<i64>>(4 + n_alias + n_fields + j)?
                    .unwrap_or_default()
                    != 0;
            }
            Ok((
                r.get::<_, Option<i64>>(0)?.unwrap_or_default(),
                r.get_ref(1).map(Cell::of)?.text(),
                r.get::<_, Option<i64>>(2)?.unwrap_or_default() != 0,
                r.get::<_, Option<i64>>(3)?.unwrap_or_default(),
                (0..n_alias)
                    .map(|i| r.get::<_, Option<i64>>(4 + i))
                    .collect::<rusqlite::Result<_>>()?,
                label_cells,
                locked,
            ))
        })
        .and_then(|rows| rows.collect())
        .map_err(sql)?;
    let mut rows = Vec::with_capacity(raw.len());
    for (row_id, label, locked, today, rowids, cells, field_locked) in raw {
        let mut out = Vec::with_capacity(cells.len());
        for (i, (f, value)) in s.fields.iter().zip(&cells).enumerate() {
            let choices = match (f.choices, &fixed[i]) {
                (Some(c), None) => {
                    let by =
                        c.by.and_then(|k| s.fields.iter().position(|g| g.key == k))
                            .map(|j| &cells[j]);
                    let key = (i, by.and_then(Cell::int).unwrap_or(i64::MIN));
                    if let Entry::Vacant(e) = by_cache.entry(key) {
                        e.insert(load_choices(db, &c, by)?);
                    }
                    by_cache.get(&key).cloned()
                }
                _ => None,
            };
            let target = match (&f.target, f.set, locked || field_locked[i]) {
                (Some(t), _, false) => {
                    let at = aliases
                        .iter()
                        .position(|a| *a == t.alias)
                        .expect("alias selected");
                    rowids[at].map(|rowid| CellRef {
                        table: t.table.into(),
                        rowid,
                        column: t.column.into(),
                    })
                }
                (None, Some((table, _)), false) => Some(CellRef {
                    table: table.into(),
                    rowid: row_id,
                    column: f.key.clone(),
                }),
                _ => None,
            };
            out.push(CellView {
                text: show(f.kind, value, today, choices.as_deref().or(fixed[i].as_deref())),
                value: value.clone(),
                target,
                choices,
            });
        }
        rows.push(RowView {
            id: row_id,
            label: row_label(&label),
            cells: out,
        });
    }
    Ok(View {
        id: id.into(),
        title: s.title,
        fields: s
            .fields
            .iter()
            .zip(fixed)
            .map(|(f, choices)| FieldView {
                key: f.key.clone(),
                label: f.label.clone(),
                kind: f.kind,
                editable: f.target.is_some() || f.set.is_some(),
                proven: f.proven,
                choices,
            })
            .collect(),
        rows,
        row_ops: RowOps {
            add: s.adds.is_some(),
            remove: s.removes.is_some(),
            proven: s.rows_proven,
        },
        children: s
            .children
            .iter()
            .map(|c| ChildView {
                key: c.key.into(),
                title: c.title.into(),
            })
            .collect(),
    })
}
