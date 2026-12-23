//! The inbox manager: every mail of a career in order with its text read out, marked read or unread, pinned (the
//! game's flag), deleted into a bin in the data folder and restored from it, and whole categories cleared. Mail the
//! game still waits on (to be read or answered, or a step of a story chain) stays.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use rusqlite::types::ValueRef;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::db::{Cell, Db, sql};
use super::edit::{Change, Edit, Writer};
use super::news::{self, Category};
use super::{Career, loc, names, strings};
use crate::games::f1_manager_24::addons::GAME_DIR;
use crate::{Error, Result};

/// The folder of deleted mail, in the game's data folder.
pub const BIN: &str = "career-bin";

/// What the game waits for before the days go on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Wait {
    Nothing,
    Reading,
    Answer,
}

impl Wait {
    fn of(block: i64) -> Self {
        match block {
            1 => Wait::Reading,
            2 => Wait::Answer,
            _ => Wait::Nothing,
        }
    }
}

/// A mail in the inbox list.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Mail {
    pub id: i64,
    pub day: i64,
    pub date: String,
    pub subject: String,
    pub from: String,
    /// The sender's StaffID, when a person sent it.
    pub from_staff: Option<i64>,
    pub icon: String,
    pub categories: Vec<Category>,
    pub unread: bool,
    pub pinned: bool,
    pub waits: Wait,
    /// The answers it offers, when it is a dilemma.
    pub answers: usize,
    pub answered: bool,
    /// A step of one of the game's story chains.
    pub chained: bool,
    /// Why it can't be deleted, when it can't.
    pub kept: Option<String>,
}

/// A body block, read out.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Section {
    pub title: Option<String>,
    pub text: String,
    pub image: Option<String>,
    pub caption: Option<String>,
}

/// An attachment row, read out.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Row {
    pub kind: i64,
    pub label: String,
    pub values: Vec<f64>,
    pub texts: Vec<String>,
}

/// A whole mail, read out.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Letter {
    pub mail: Mail,
    pub role: Option<String>,
    pub sections: Vec<Section>,
    pub heading: Option<String>,
    pub rows: Vec<Row>,
    /// (address, label).
    pub links: Vec<(String, String)>,
}

/// Rows by table: each row's columns by name.
pub type Tables = Vec<(String, Vec<BTreeMap<String, Value>>)>;

/// A deleted mail with every row it had.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Binned {
    pub id: i64,
    pub day: i64,
    pub subject: String,
    pub from: String,
    /// Seconds since the Unix epoch.
    pub deleted: i64,
    pub rows: Tables,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Bin {
    career: String,
    mails: Vec<Binned>,
}

/// The tables a mail's rows are in, parents first, with the column that ties each to the mail.
const TABLES: [(&str, &str); 8] = [
    ("Mail_Inbox", "MailID"),
    ("Mail_Inbox_Sections", "MailID"),
    ("Mail_Inbox_Links", "MailID"),
    ("Mail_Dilemmas_Responses", "MailID"),
    ("Mail_Dilemmas_ResponseEffects", "MailID"),
    ("Mail_Inbox_Attachments", "MailID"),
    ("Mail_Inbox_AttachmentStats", "AttachmentID"),
    ("Mail_Inbox_AttachmentStats_Values", "AttachmentStatID"),
];
const STRING_VALUES: &str = "Mail_Inbox_AttachmentStats_StringValues";

/// Turns the game's mail HTML into plain text: paragraphs and line breaks kept, tags dropped.
pub fn unhtml(text: &str) -> String {
    let spaced = text
        .replace("</p><p>", "\n\n")
        .replace("<br>", "\n")
        .replace("<br/>", "\n")
        .replace("<br />", "\n");
    let mut out = String::with_capacity(spaced.len());
    let mut in_tag = false;
    for c in spaced.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&amp;", "&")
        .trim()
        .to_owned()
}

/// Reads a text of the database out: the editor's own texts from `texts`, the game's keys as the game's English
/// text once the launcher has read it.
struct Reader {
    texts: BTreeMap<String, strings::Texts>,
    game: Option<std::sync::Arc<std::collections::HashMap<String, String>>>,
}

impl Reader {
    fn new(root: &Path, career: &str) -> Self {
        Self {
            texts: match career.is_empty() {
                true => BTreeMap::new(),
                false => strings::load(root, career).texts,
            },
            game: loc::game_text(),
        }
    }

    fn dressed(mut self, teams: &BTreeMap<String, String>) -> Self {
        for (key, name) in teams {
            let key = key.trim_start_matches('[').trim_end_matches(']');
            self.texts
                .entry(key.to_owned())
                .or_insert_with(|| strings::Texts::from([("en".to_owned(), name.clone())]));
        }
        self
    }

    fn text(&self, raw: &str) -> String {
        let own = raw
            .strip_prefix('[')
            .and_then(|r| r.strip_suffix(']'))
            .and_then(|k| self.texts.get(k))
            .and_then(|t| t.get("en"));
        unhtml(&match own {
            Some(t) => t.clone(),
            None => loc::plain_in(raw, self.game.as_deref()),
        })
    }

    fn maybe(&self, raw: Option<String>) -> Option<String> {
        raw.filter(|r| !r.trim().is_empty())
            .map(|r| self.text(&r))
            .filter(|t| !t.trim().is_empty())
    }
}

fn why_kept(waits: Wait, answers: usize, answered: bool, chained: bool) -> Option<String> {
    if waits == Wait::Answer || (answers > 0 && !answered) {
        Some("the game waits for an answer to it".into())
    } else if waits == Wait::Reading {
        Some("the game waits for it to be read".into())
    } else if chained {
        Some("it is a step of a story chain".into())
    } else {
        None
    }
}

const LIST: &str = "SELECT m.MailID, m.Day, m.Subject, m.Icon, m.ReferenceID, m.SenderName, m.Filters, m.Unread, \
     m.Flagged, m.BlockType, \
     (SELECT count(*) FROM Mail_Dilemmas_Responses r WHERE r.MailID = m.MailID), \
     (SELECT count(*) FROM Mail_Dilemmas_Responses r WHERE r.MailID = m.MailID AND r.Selected <> 0), \
     EXISTS (SELECT 1 FROM Mail_ChainSequences c WHERE c.MailID = m.MailID), m.SenderSubLabel \
     FROM Mail_Inbox m";

fn mails(
    db: &Db,
    reader: &Reader,
    filter: &str,
    p: &[&dyn rusqlite::ToSql],
) -> Result<Vec<(Mail, Option<String>)>> {
    let mut stmt = db
        .conn
        .prepare(&format!("{LIST} {filter} ORDER BY m.Day DESC, m.MailID DESC"))
        .map_err(sql)?;
    let raw = stmt
        .query_map(p, |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, Option<i64>>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, Option<String>>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, Option<i64>>(8)?,
                r.get::<_, i64>(9)?,
                r.get::<_, i64>(10)?,
                r.get::<_, i64>(11)?,
                r.get::<_, bool>(12)?,
                r.get::<_, Option<String>>(13)?,
            ))
        })
        .map_err(sql)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(sql)?;
    let mut out = Vec::with_capacity(raw.len());
    for (
        id,
        day,
        subject,
        icon,
        reference,
        sender,
        filters,
        unread,
        flagged,
        block,
        answers,
        picked,
        chained,
        role,
    ) in raw
    {
        let from = match reference {
            -1 => reader.maybe(sender).unwrap_or_default(),
            staff => news::full_name(db, staff)?
                .map(|n| loc::plain(&n))
                .unwrap_or_else(|| format!("person {staff}")),
        };
        let waits = Wait::of(block);
        let answers = answers as usize;
        let answered = picked > 0;
        let day = day.unwrap_or_default();
        out.push((
            Mail {
                id,
                day,
                date: names::date(day),
                subject: reader.maybe(subject).unwrap_or_default(),
                from,
                from_staff: (reference != -1).then_some(reference),
                icon: icon.unwrap_or_default(),
                categories: Category::of(filters),
                unread: unread != 0,
                pinned: flagged.unwrap_or(0) != 0,
                waits,
                answers,
                answered,
                chained,
                kept: why_kept(waits, answers, answered, chained),
            },
            match reference {
                -1 => reader.maybe(role),
                _ => None,
            },
        ));
    }
    Ok(out)
}

fn career_of(c: &Career) -> String {
    c.meta().map(|m| m.career_id).unwrap_or_default()
}

fn game_dir(root: &Path) -> PathBuf {
    root.join(GAME_DIR)
}

fn bin_path(root: &Path, career: &str) -> PathBuf {
    let tag: String = career.chars().filter(char::is_ascii_alphanumeric).collect();
    game_dir(root)
        .join(BIN)
        .join(format!("{}.json", tag.to_ascii_uppercase()))
}

fn load_bin(root: &Path, career: &str) -> Bin {
    let mut b: Bin = crate::read_json(&bin_path(root, career)).unwrap_or_default();
    b.career = career.to_owned();
    b
}

fn json_of(v: ValueRef) -> Value {
    match v {
        ValueRef::Null | ValueRef::Blob(_) => Value::Null,
        ValueRef::Integer(i) => Value::from(i),
        ValueRef::Real(r) => Value::from(r),
        ValueRef::Text(t) => Value::String(String::from_utf8_lossy(t).into_owned()),
    }
}

fn select(db: &Db, table: &str, column: &str, ids: &[i64]) -> Result<Vec<BTreeMap<String, Value>>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let list = ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
    let mut stmt = db
        .conn
        .prepare(&format!("SELECT * FROM {table} WHERE {column} IN ({list})"))
        .map_err(sql)?;
    let names: Vec<String> = stmt.column_names().map(str::to_owned).collect();
    let rows = stmt
        .query_map([], |r| {
            let mut m = BTreeMap::new();
            for (i, n) in names.iter().enumerate() {
                m.insert(n.clone(), json_of(r.get_ref(i)?));
            }
            Ok(m)
        })
        .map_err(sql)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(sql)?;
    Ok(rows)
}

fn ids_of(rows: &[BTreeMap<String, Value>], column: &str) -> Vec<i64> {
    rows.iter()
        .filter_map(|r| r.get(column).and_then(Value::as_i64))
        .collect()
}

/// Every row of mail `mail`, by table, parents first.
fn rows_of(db: &Db, mail: i64) -> Result<Tables> {
    let mut out: Tables = Vec::new();
    let mut attachments = Vec::new();
    let mut stats = Vec::new();
    for (table, column) in TABLES {
        let ids = match column {
            "MailID" => vec![mail],
            "AttachmentID" => attachments.clone(),
            _ => stats.clone(),
        };
        let rows = select(db, table, column, &ids)?;
        match table {
            "Mail_Inbox_Attachments" => attachments = ids_of(&rows, "AttachmentID"),
            "Mail_Inbox_AttachmentStats" => stats = ids_of(&rows, "AttachmentStatID"),
            _ => {}
        }
        out.push((table.to_owned(), rows));
    }
    out.push((
        STRING_VALUES.to_owned(),
        select(db, STRING_VALUES, "AttachmentStatID", &stats)?,
    ));
    Ok(out)
}

/// Deletes every row of mail `mail`, children first.
pub(super) fn remove_rows(w: &mut Writer, mail: i64) -> Result<()> {
    let attachments = "SELECT AttachmentID FROM Mail_Inbox_Attachments WHERE MailID = ?1";
    let stats = format!(
        "SELECT AttachmentStatID FROM Mail_Inbox_AttachmentStats WHERE AttachmentID IN ({attachments})"
    );
    let steps = [
        (STRING_VALUES, format!("AttachmentStatID IN ({stats})")),
        (
            "Mail_Inbox_AttachmentStats_Values",
            format!("AttachmentStatID IN ({stats})"),
        ),
        (
            "Mail_Inbox_AttachmentStats",
            format!("AttachmentID IN ({attachments})"),
        ),
        ("Mail_Inbox_Attachments", "MailID = ?1".to_owned()),
        ("Mail_Dilemmas_ResponseEffects", "MailID = ?1".to_owned()),
        ("Mail_Dilemmas_Responses", "MailID = ?1".to_owned()),
        ("Mail_Inbox_Links", "MailID = ?1".to_owned()),
        ("Mail_Inbox_Sections", "MailID = ?1".to_owned()),
        ("Mail_Inbox", "MailID = ?1".to_owned()),
    ];
    for (table, filter) in steps {
        let rowids: Vec<i64> = w
            .db()
            .conn
            .prepare(&format!(
                "SELECT rowid FROM {table} WHERE {filter} ORDER BY rowid"
            ))
            .and_then(|mut q| q.query_map([mail], |r| r.get(0))?.collect())
            .map_err(sql)?;
        for rowid in rowids {
            w.delete(table, rowid)?;
        }
    }
    Ok(())
}

fn cell_of(v: &Value) -> Cell {
    match v {
        Value::Null => Cell::Null,
        Value::Bool(b) => Cell::Int(i64::from(*b)),
        Value::Number(n) => match n.as_i64() {
            Some(i) => Cell::Int(i),
            None => Cell::Real(n.as_f64().unwrap_or_default()),
        },
        Value::String(s) => Cell::Text(s.clone()),
        other => Cell::Text(other.to_string()),
    }
}

/// Puts a binned mail's rows back: as its own id when that is free, otherwise as a new one, with new attachment
/// ids. Gives the mail's id.
fn put_back(w: &mut Writer, b: &Binned) -> Result<i64> {
    let taken: Option<i64> = news::one(w.db(), "SELECT MailID FROM Mail_Inbox WHERE MailID = ?1", [b.id])?;
    let mail = match taken {
        None => b.id,
        Some(_) => news::next_mail(w.db())?,
    };
    let mut attachment = news::next_id(w.db(), "Mail_Inbox_Attachments", "AttachmentID")?;
    let mut stat = news::next_id(w.db(), "Mail_Inbox_AttachmentStats", "AttachmentStatID")?;
    let mut attachments: HashMap<i64, i64> = HashMap::new();
    let mut stats: HashMap<i64, i64> = HashMap::new();
    for (table, rows) in &b.rows {
        if !TABLES.iter().any(|(t, _)| t == table) && table != STRING_VALUES {
            return Err(Error::Other(format!(
                "the bin names a table {table} that isn't a mail's"
            )));
        }
        for row in rows {
            let mut row = row.clone();
            if row.contains_key("MailID") {
                row.insert("MailID".into(), Value::from(mail));
            }
            if let Some(old) = row.get("AttachmentID").and_then(Value::as_i64) {
                let new = *attachments.entry(old).or_insert_with(|| {
                    attachment += 1;
                    attachment - 1
                });
                row.insert("AttachmentID".into(), Value::from(new));
            }
            if let Some(old) = row.get("AttachmentStatID").and_then(Value::as_i64) {
                let new = *stats.entry(old).or_insert_with(|| {
                    stat += 1;
                    stat - 1
                });
                row.insert("AttachmentStatID".into(), Value::from(new));
            }
            let values: Vec<(&str, Cell)> = row.iter().map(|(c, v)| (c.as_str(), cell_of(v))).collect();
            w.insert(table, &values)?;
        }
    }
    Ok(mail)
}

fn subject_of(b: &Binned) -> Cell {
    b.rows
        .iter()
        .find(|(t, _)| t == "Mail_Inbox")
        .and_then(|(_, rows)| rows.first())
        .and_then(|r| r.get("Subject"))
        .and_then(Value::as_str)
        .map_or(Cell::Null, |s| Cell::Text(s.to_owned()))
}

impl Career {
    /// Every mail, newest first; `root` is the data folder, for the editor's own texts.
    pub fn inbox(&self, root: &Path) -> Result<Vec<Mail>> {
        let reader = Reader::new(root, &career_of(self)).dressed(&self.dress.names);
        Ok(mails(&self.db, &reader, "", &[])?
            .into_iter()
            .map(|(m, _)| m)
            .collect())
    }

    /// The mail `id`, whole.
    pub fn letter(&self, id: i64, root: &Path) -> Result<Letter> {
        let reader = Reader::new(root, &career_of(self)).dressed(&self.dress.names);
        let (mail, role) = mails(&self.db, &reader, "WHERE m.MailID = ?1", &[&id])?
            .into_iter()
            .next()
            .ok_or_else(|| Error::Other(format!("the career has no mail {id}")))?;
        let db = &self.db;
        let mut stmt = db
            .conn
            .prepare("SELECT Title, Text, Image, ImageCaption FROM Mail_Inbox_Sections WHERE MailID = ?1 ORDER BY Number")
            .map_err(sql)?;
        let sections = stmt
            .query_map([id], |r| {
                Ok((
                    r.get::<_, Option<String>>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, Option<String>>(3)?,
                ))
            })
            .map_err(sql)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(sql)?
            .into_iter()
            .map(|(title, text, image, caption)| Section {
                title: reader.maybe(title),
                text: reader.maybe(text).unwrap_or_default(),
                image: image.filter(|i| !i.is_empty()),
                caption: reader.maybe(caption),
            })
            .collect();
        let heading: Option<String> = news::one(
            db,
            "SELECT Name FROM Mail_Inbox_Attachments WHERE MailID = ?1 ORDER BY AttachmentID LIMIT 1",
            [id],
        )?;
        let mut stmt = db
            .conn
            .prepare(
                "SELECT s.AttachmentStatID, s.Name, s.Type FROM Mail_Inbox_AttachmentStats s \
                 JOIN Mail_Inbox_Attachments a USING (AttachmentID) WHERE a.MailID = ?1 \
                 ORDER BY a.AttachmentID, s.AttachmentStatID",
            )
            .map_err(sql)?;
        let stats = stmt
            .query_map([id], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?))
            })
            .map_err(sql)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(sql)?;
        let mut rows = Vec::with_capacity(stats.len());
        for (stat, name, kind) in stats {
            let mut values = db
                .conn
                .prepare("SELECT Value FROM Mail_Inbox_AttachmentStats_Values WHERE AttachmentStatID = ?1 ORDER BY Number")
                .map_err(sql)?;
            let values = values
                .query_map([stat], |r| r.get::<_, f64>(0))
                .map_err(sql)?
                .collect::<rusqlite::Result<Vec<_>>>()
                .map_err(sql)?;
            let mut texts = db
                .conn
                .prepare(&format!(
                    "SELECT Value FROM {STRING_VALUES} WHERE AttachmentStatID = ?1 ORDER BY Number"
                ))
                .map_err(sql)?;
            let texts = texts
                .query_map([stat], |r| r.get::<_, String>(0))
                .map_err(sql)?
                .collect::<rusqlite::Result<Vec<_>>>()
                .map_err(sql)?
                .iter()
                .map(|t| reader.text(t))
                .collect();
            rows.push(Row {
                kind,
                label: reader.text(&name),
                values,
                texts,
            });
        }
        let mut stmt = db
            .conn
            .prepare("SELECT Address, Label FROM Mail_Inbox_Links WHERE MailID = ?1 ORDER BY LinkNumber")
            .map_err(sql)?;
        let links = stmt
            .query_map([id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .map_err(sql)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(sql)?
            .into_iter()
            .map(|(a, l)| (a, reader.text(&l)))
            .collect();
        Ok(Letter {
            mail,
            role,
            sections,
            heading: reader.maybe(heading).filter(|h| !h.trim().is_empty()),
            rows,
            links,
        })
    }

    fn mail_edits(&mut self, ids: &[i64], column: &str, value: i64, what: &str) -> Result<Vec<Change>> {
        let reader = Reader::new(Path::new(""), "");
        let mut edits = Vec::new();
        let mut labels = HashMap::new();
        for id in ids {
            let (mail, _) = mails(&self.db, &reader, "WHERE m.MailID = ?1", &[id])?
                .into_iter()
                .next()
                .ok_or_else(|| Error::Other(format!("the career has no mail {id}")))?;
            labels.insert(*id, format!("Inbox: \"{}\" {what}", mail.subject));
            edits.push(Edit {
                table: "Mail_Inbox".into(),
                rowid: *id,
                column: column.into(),
                value: Cell::Int(value),
            });
            if column == "Unread" && value == 0 && mail.waits == Wait::Reading {
                edits.push(Edit {
                    table: "Mail_Inbox".into(),
                    rowid: *id,
                    column: "BlockType".into(),
                    value: Cell::Int(0),
                });
            }
        }
        self.write(|w| {
            for e in &edits {
                w.label(labels.get(&e.rowid).cloned().unwrap_or_default());
                w.set(e)?;
            }
            Ok(())
        })
        .map(|(_, made)| made)
    }

    /// Marks the mail `ids` read or unread; reading a mail the game waits to be read lets the days go on, as in the
    /// game.
    pub fn mark_read(&mut self, ids: &[i64], read: bool) -> Result<Vec<Change>> {
        let what = if read { "marked read" } else { "marked unread" };
        self.mail_edits(ids, "Unread", i64::from(!read), what)
    }

    /// Pins the mail `ids` (the game's flag), or unpins them.
    pub fn pin(&mut self, ids: &[i64], on: bool) -> Result<Vec<Change>> {
        let what = if on { "pinned" } else { "unpinned" };
        self.mail_edits(ids, "Flagged", i64::from(on), what)
    }

    /// Deletes the mail `ids` into the bin of the data folder `root`, from where [`Career::restore`] puts them back.
    /// Mail the game waits on is refused, and nothing is deleted then.
    pub fn delete_mail(&mut self, ids: &[i64], root: &Path) -> Result<Vec<Change>> {
        let reader = Reader::new(root, &career_of(self)).dressed(&self.dress.names);
        let mut doomed = Vec::new();
        for id in ids {
            let (mail, _) = mails(&self.db, &reader, "WHERE m.MailID = ?1", &[id])?
                .into_iter()
                .next()
                .ok_or_else(|| Error::Other(format!("the career has no mail {id}")))?;
            if let Some(why) = &mail.kept {
                return Err(Error::Other(format!("\"{}\" stays: {why}", mail.subject)));
            }
            doomed.push(mail);
        }
        let career = career_of(self);
        let now = crate::time::now_secs();
        let mut binned = Vec::new();
        for m in &doomed {
            binned.push(Binned {
                id: m.id,
                day: m.day,
                subject: m.subject.clone(),
                from: m.from.clone(),
                deleted: now,
                rows: rows_of(&self.db, m.id)?,
            });
        }
        let (_, made) = self.write(|w| {
            for m in &doomed {
                w.label(format!("Inbox: \"{}\" deleted", m.subject));
                remove_rows(w, m.id)?;
            }
            Ok(())
        })?;
        let mut bin = load_bin(root, &career);
        bin.mails.retain(|b| !ids.contains(&b.id));
        bin.mails.extend(binned);
        crate::write_json_shared(&bin_path(root, &career), &bin)?;
        Ok(made)
    }

    /// The mail deleted from this career, newest deletion first.
    pub fn bin(&self, root: &Path) -> Vec<Binned> {
        let mut mails = load_bin(root, &career_of(self)).mails;
        mails.sort_by(|a, b| b.deleted.cmp(&a.deleted).then(b.id.cmp(&a.id)));
        mails
    }

    /// Puts the deleted mail `id` back into the inbox.
    pub fn restore(&mut self, id: i64, root: &Path) -> Result<Vec<Change>> {
        let career = career_of(self);
        let mut bin = load_bin(root, &career);
        let at = bin
            .mails
            .iter()
            .position(|b| b.id == id)
            .ok_or_else(|| Error::Other(format!("mail {id} is not in the bin")))?;
        let b = bin.mails[at].clone();
        let same: Option<i64> = news::one(
            &self.db,
            "SELECT MailID FROM Mail_Inbox WHERE MailID = ?1 AND Day IS ?2 AND Subject IS ?3",
            rusqlite::params![b.id, b.day, subject_of(&b).sql()],
        )?;
        if same.is_some() {
            return Err(Error::Other(format!("\"{}\" is in the inbox already", b.subject)));
        }
        let (_, made) = self.write(|w| {
            w.label(format!("Inbox: \"{}\" restored", b.subject));
            put_back(w, &b)
        })?;
        bin.mails.remove(at);
        match bin.mails.is_empty() {
            true => {
                let p = bin_path(root, &career);
                std::fs::remove_file(&p).ok();
            }
            false => crate::write_json_shared(&bin_path(root, &career), &bin)?,
        }
        Ok(made)
    }

    /// Deletes every read, unpinned mail filed under `category` that the game doesn't wait on; gives the changes.
    pub fn clear(&mut self, category: Category, root: &Path) -> Result<Vec<Change>> {
        let ids: Vec<i64> = self
            .inbox(root)?
            .into_iter()
            .filter(|m| m.categories.contains(&category) && !m.unread && !m.pinned && m.kept.is_none())
            .map(|m| m.id)
            .collect();
        match ids.is_empty() {
            true => Ok(Vec::new()),
            false => self.delete_mail(&ids, root),
        }
    }
}

/// The bins' folder, for [`strings::orphans`].
pub(super) fn bin_dir(root: &Path) -> PathBuf {
    game_dir(root).join(BIN)
}
