//! What the game's own SQLite can read. F1 Manager 2024 has 3.40.1 built in and the launcher a newer one, so SQL
//! that runs here can leave a trigger, view, table or index the game can't parse. SQLite reads the whole schema
//! before its first query, so one such entry stops the game from opening the career at all.
//!
//! The rules are the differences between the grammar and the functions of 3.40.1 and of [`BUNDLED`]. When that
//! changes, compare the two again; the tests hold the rules against a real 3.40.1 in CI.

use std::collections::BTreeSet;

use rusqlite::Connection;

pub const GAME: &str = "3.40.1";
#[cfg(test)]
pub const BUNDLED: &str = "3.55.0";

const NEWER_FUNCTIONS: &[&str] = &[
    "concat",
    "concat_ws",
    "if",
    "json_array_insert",
    "json_error_position",
    "json_pretty",
    "median",
    "octet_length",
    "percentile",
    "percentile_cont",
    "percentile_disc",
    "string_agg",
    "timediff",
    "unhex",
    "unistr",
    "unistr_quote",
];

/// The tables, indexes, views and triggers of a database, each with its definition.
pub type Schema = BTreeSet<(String, String, String)>;

pub fn schema(conn: &Connection) -> rusqlite::Result<Schema> {
    conn.prepare("SELECT type, name, sql FROM main.sqlite_master WHERE sql IS NOT NULL")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect()
}

/// What [`check`] found in the entries a change added.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    Nothing,
    /// The game opens the career, but what the entry does may fail in it.
    Doubt(String),
    /// The game could not open a career with it.
    Unreadable(String),
}

/// What the game would make of the entries `conn` has beyond `before`.
pub fn check(conn: &Connection, before: &Schema) -> rusqlite::Result<Found> {
    let mut found = Found::Nothing;
    for (kind, name, sql) in schema(conn)?.difference(before) {
        if let Some(what) = newer_syntax(sql) {
            return Ok(Found::Unreadable(format!(
                "its {kind} {name} uses {what}, which the SQLite in F1 Manager 2024 ({GAME}) can't read, so the game \
                 could not open a career with it"
            )));
        }
        if let Some(what) = newer_function(sql) {
            found = Found::Doubt(format!(
                "its {kind} {name} seems to use {what}, which the SQLite in F1 Manager 2024 ({GAME}) doesn't have"
            ));
        }
    }
    Ok(found)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Word,
    Quoted,
    Number,
    Mark,
}

#[derive(Debug, Clone, Copy)]
struct Token<'a> {
    kind: Kind,
    text: &'a str,
}

impl Token<'_> {
    fn is(&self, word: &str) -> bool {
        self.kind != Kind::Quoted && self.text.eq_ignore_ascii_case(word)
    }

    fn any(&self, words: &[&str]) -> bool {
        words.iter().any(|w| self.is(w))
    }
}

fn tokens(sql: &str) -> Vec<Token<'_>> {
    let mut out = Vec::new();
    let mut rest = sql;
    while let Some(c) = rest.chars().next() {
        let word = |c: char| c.is_alphanumeric() || c == '_' || c == '$' || !c.is_ascii();
        let (kind, len) = match c {
            _ if c.is_whitespace() => (None, c.len_utf8()),
            '-' if rest.starts_with("--") => (None, rest.find('\n').unwrap_or(rest.len())),
            '/' if rest.starts_with("/*") => (None, rest[2..].find("*/").map_or(rest.len(), |n| n + 4)),
            '\'' | '"' | '`' | '[' => (Some(Kind::Quoted), quoted(rest, if c == '[' { ']' } else { c })),
            '0'..='9' => (
                Some(Kind::Number),
                rest.find(|c: char| !word(c) && c != '.').unwrap_or(rest.len()),
            ),
            _ if word(c) => (
                Some(Kind::Word),
                rest.find(|c: char| !word(c)).unwrap_or(rest.len()),
            ),
            _ => (Some(Kind::Mark), c.len_utf8()),
        };
        if let Some(kind) = kind {
            out.push(Token {
                kind,
                text: &rest[..len],
            });
        }
        rest = &rest[len..];
    }
    out
}

fn quoted(text: &str, end: char) -> usize {
    let mut at = 1;
    while let Some(n) = text[at..].find(end) {
        at += n + 1;
        if end == ']' || !text[at..].starts_with(end) {
            return at;
        }
        at += 1;
    }
    text.len()
}

struct Call {
    /// Where its bracket opens and closes.
    from: usize,
    to: usize,
    /// The word before the bracket; empty for none.
    name: String,
    commas: Vec<usize>,
    /// Whether ORDER stands in it, not in a bracket of its own.
    ordered: bool,
}

fn calls(t: &[Token<'_>]) -> Vec<Call> {
    let mut open: Vec<Call> = Vec::new();
    let mut done = Vec::new();
    for (i, token) in t.iter().enumerate() {
        if token.is("(") {
            let name = i
                .checked_sub(1)
                .filter(|&p| t[p].kind == Kind::Word)
                .map(|p| t[p].text.to_ascii_lowercase())
                .unwrap_or_default();
            open.push(Call {
                from: i,
                to: i,
                name,
                commas: Vec::new(),
                ordered: false,
            });
        } else if token.is(")") {
            done.extend(open.pop().map(|c| Call { to: i, ..c }));
        } else if let Some(c) = open.last_mut() {
            if token.is(",") {
                c.commas.push(i);
            }
            c.ordered |= token.is("order");
        }
    }
    done
}

/// Syntax in the definition `sql` that the game's SQLite doesn't have: it can't read the schema with it.
fn newer_syntax(sql: &str) -> Option<String> {
    let t = tokens(sql);
    aliased(&t)
        .or_else(|| {
            t.iter()
                .find(|t| t.kind == Kind::Number && t.text.contains('_'))
                .map(|t| format!("the number {}", t.text))
        })
        .or_else(|| {
            calls(&t).into_iter().find_map(|c| {
                let query = t[c.from + 1].any(&["select", "with", "values", "("]);
                if c.ordered && !query && !matches!(c.name.as_str(), "" | "over" | "as") {
                    return Some(format!("ORDER BY inside {}()", c.name));
                }
                let worked_out = c.name == "raise" && c.commas.first().is_some_and(|n| c.to - n != 2);
                worked_out.then(|| "RAISE() with a message that is worked out".into())
            })
        })
}

/// A function in `sql` that the game's SQLite doesn't have. It looks a function up only when it runs the entry.
fn newer_function(sql: &str) -> Option<String> {
    calls(&tokens(sql)).into_iter().find_map(|c| {
        let given = c.commas.len() + 1;
        let new = NEWER_FUNCTIONS.contains(&c.name.as_str())
            || c.name.starts_with("jsonb")
            || (c.name == "iif" && given != 3)
            || (c.name == "json_valid" && given == 2);
        new.then(|| format!("{}() with {given} argument(s)", c.name))
    })
}

/// A trigger's `DELETE FROM t AS x`, `UPDATE t AS x` or `INSERT INTO t AS x`: 3.40.1 knows no alias there.
fn aliased(t: &[Token<'_>]) -> Option<String> {
    if !t.iter().take(3).any(|t| t.is("trigger")) {
        return None;
    }
    let begin = t.iter().position(|t| t.is("begin"))?;
    t[begin + 1..].split(|t| t.is(";")).find_map(|s| {
        s.first()
            .filter(|v| v.any(&["delete", "update", "insert", "replace"]))?;
        let mut at = 1;
        if s.get(at)?.is("or") {
            at += 2;
        }
        if s.get(at)?.any(&["from", "into"]) {
            at += 1;
        }
        let table = s.get(at)?;
        s.get(at + 1)?.is("as").then(|| {
            let words = s[..at].iter().map(|w| w.text.to_ascii_uppercase());
            let words = words.collect::<Vec<_>>().join(" ");
            format!("\"{words} {} AS\"", table.text)
        })
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use super::*;

    /// The `sqlite3` program of [`GAME`] that CI builds; the tests that ask it are only skipped outside CI's Linux job.
    fn real() -> Option<PathBuf> {
        let at = std::env::var_os("SWOFTY_SQLITE_3401").map(PathBuf::from);
        assert!(
            at.is_some() || !cfg!(target_os = "linux") || std::env::var_os("GITHUB_ACTIONS").is_none(),
            "SWOFTY_SQLITE_3401 is not set"
        );
        at
    }

    /// What the game's SQLite says to `sql` on the database at `path`.
    pub(crate) fn asked(path: &Path, sql: &str) -> Option<Result<String, String>> {
        let out = Command::new(real()?)
            .arg("-bail")
            .arg(path)
            .arg(sql)
            .output()
            .unwrap();
        let text = |b: &[u8]| String::from_utf8_lossy(b).trim().to_owned();
        Some(match out.status.success() {
            true => Ok(text(&out.stdout)),
            false => Err(text(&out.stderr)),
        })
    }

    #[test]
    fn the_rules_are_for_the_sqlite_the_launcher_has() {
        assert_eq!(
            rusqlite::version(),
            BUNDLED,
            "compare the grammar and functions with {GAME} again"
        );
    }

    #[test]
    fn the_real_one_is_the_games_version() {
        if let Some(said) = asked(Path::new(":memory:"), "SELECT sqlite_version()") {
            assert_eq!(said.unwrap(), GAME);
        }
    }

    #[test]
    fn what_the_game_cannot_read_is_told_from_what_it_can() {
        let on_day = |body: &str| format!("CREATE TRIGGER z AFTER UPDATE OF d ON p BEGIN {body}; END");
        let refused = [
            on_day("DELETE FROM a AS q WHERE q.x = 1"),
            on_day("SELECT 1; delete from \"a\" as q"),
            on_day("UPDATE a AS q SET x = 1"),
            on_day("UPDATE OR IGNORE a AS q SET x = 1"),
            on_day("INSERT INTO a AS q VALUES (1, 2)"),
            on_day("INSERT OR IGNORE INTO a AS q VALUES (1, 2)"),
            on_day("REPLACE INTO a AS q VALUES (1, 2)"),
            on_day("UPDATE a SET y = (SELECT group_concat(x ORDER BY y) FROM a)"),
            on_day("UPDATE a SET y = 1_000"),
            on_day("SELECT RAISE(ABORT, 'a' || 'b')"),
        ];
        let doubted = [
            on_day("UPDATE a SET y = concat(x, 1)"),
            on_day("UPDATE a SET y = if(x, 1, 2)"),
            on_day("UPDATE a SET y = iif(x, 1)"),
            on_day("UPDATE a SET y = octet_length(x)"),
            on_day("UPDATE a SET y = jsonb('{}')"),
            "CREATE VIEW z AS SELECT string_agg(x, ',') FROM a".to_owned(),
        ];
        let read = [
            on_day("DELETE FROM a WHERE x = 1"),
            on_day("DELETE FROM a WHERE x IN (SELECT q.x FROM a AS q ORDER BY q.y)"),
            on_day("UPDATE a SET y = q.y FROM a AS q WHERE q.x = a.x"),
            on_day("INSERT OR IGNORE INTO a SELECT q.x, q.y FROM a AS q"),
            on_day("INSERT INTO a SELECT x, sum(y) OVER (PARTITION BY x ORDER BY y) FROM a"),
            on_day("INSERT INTO a SELECT x, sum(y) OVER w FROM a WINDOW w AS (ORDER BY y)"),
            on_day("UPDATE a SET y = iif(x, 1, 2), x = 1.5e3 -- concat(x)\n"),
            on_day("UPDATE a SET y = 'DELETE FROM a AS q; concat(1)' /* 1_000 */"),
            on_day("SELECT RAISE(IGNORE)"),
            on_day("SELECT RAISE(ABORT, 'it''s off') WHERE 0"),
            "CREATE VIEW z AS SELECT q.x FROM a AS q ORDER BY q.y".to_owned(),
            "CREATE TABLE z (n INTEGER PRIMARY KEY, \"order\" TEXT DEFAULT (upper('a')))".to_owned(),
        ];
        let dir = std::env::temp_dir().join(format!("swofty-game-sqlite-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.db");
        let all = [(&refused[..], 2), (&doubted[..], 1), (&read[..], 0)];
        for (sql, bad) in all
            .iter()
            .flat_map(|(list, bad)| list.iter().map(move |s| (s, *bad)))
        {
            std::fs::remove_file(&path).ok();
            let c = Connection::open(&path).unwrap();
            c.execute_batch("CREATE TABLE a (x, y); CREATE TABLE p (d); INSERT INTO p VALUES (1)")
                .unwrap();
            let before = schema(&c).unwrap();
            c.execute_batch(sql).unwrap_or_else(|e| panic!("{sql}: {e}"));
            let found = match check(&c, &before).unwrap() {
                Found::Nothing => 0,
                Found::Doubt(_) => 1,
                Found::Unreadable(_) => 2,
            };
            assert_eq!(found, bad, "{sql}");
            drop(c);
            let view = if sql.starts_with("CREATE VIEW") {
                "SELECT * FROM z"
            } else {
                "SELECT 1"
            };
            if let Some(said) = asked(&path, "SELECT * FROM p") {
                assert_eq!(said.is_err(), bad == 2, "{sql}: {said:?}");
            }
            if let Some(said) = asked(&path, &format!("UPDATE p SET d = 2; {view}")) {
                assert_eq!(said.is_err(), bad > 0, "{sql}: {said:?}");
            }
        }
        std::fs::remove_dir_all(&dir).ok();
    }
}
