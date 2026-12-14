use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Serialize;

use super::{dates, shift};
use crate::games::f1_manager_24::build::careers::TABLE as MARKER;
use crate::games::f1_manager_24::career::db::Db;
use crate::games::f1_manager_24::career::describe;
use crate::games::f1_manager_24::saves::{self, Save};
use crate::{Error, Result, io_err};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Races {
    Total,
    NoSprints,
}

pub const RACES_IN_SEASON: Races = Races::Total;

pub fn races_in_season(db: &Db, rule: Races) -> Result<i64> {
    let which = match rule {
        Races::Total => "",
        Races::NoSprints => " AND WeekendType <> 1",
    };
    db.conn
        .query_row(
            &format!(
                "SELECT count(*) FROM Races WHERE SeasonID = (SELECT CurrentSeason FROM Player_State){which}"
            ),
            [],
            |r| r.get(0),
        )
        .map_err(|e| Error::Other(format!("season rewrite: {e}")))
}

static NEXT: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Started {
    pub career: String,
    pub year: i64,
    pub day: i64,
    pub races: i64,
    pub backup: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Of {
    pub career: String,
    pub year: i64,
}

pub fn career_of(save: &Save) -> Result<Of> {
    let db = Db::open(&save.db)?;
    let marker = |key: &str| -> Option<String> {
        db.conn
            .query_row(
                &format!("SELECT Value FROM {MARKER} WHERE Key = ?1"),
                [key],
                |r| r.get(0),
            )
            .ok()
    };
    let season: i64 = db
        .conn
        .query_row("SELECT CurrentSeason FROM Player_State", [], |r| {
            r.get::<_, Option<i64>>(0)
        })
        .ok()
        .flatten()
        .unwrap_or_default();
    Ok(match marker("career") {
        Some(career) => Of {
            year: marker("year").and_then(|y| y.parse().ok()).unwrap_or(season),
            career,
        },
        None => Of {
            career: "stock".into(),
            year: season,
        },
    })
}

fn temp(tag: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "swofty-f1m-{tag}-{}-{}.db",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ))
}

pub fn backup_path(save: &Path) -> PathBuf {
    let name = save
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    save.with_file_name(format!("{name}.swofty-pre-start"))
}

pub fn rewrite_save(save: &Save, season: &Path, volta: &[u8], created: &str) -> Result<(Save, shift::Done)> {
    let db = Db::open(&save.db)?;
    let volta_path = temp("volta");
    std::fs::write(&volta_path, volta).map_err(io_err(&volta_path))?;
    let done = shift::rewrite(&db, season, &volta_path, created);
    std::fs::remove_file(&volta_path).ok();
    let done = done?;
    let bytes = db.bytes()?;
    let mut out = save.clone();
    out.db = bytes.clone();
    out.older[0] = bytes;
    describe(&db, &mut out)?;
    let counted = races_in_season(&db, RACES_IN_SEASON)?;
    if let Ok(n) = i8::try_from(counted) {
        out.set_meta(
            "RacesInSeason",
            crate::games::f1_manager_24::saves::gvas::Value::Int8(n),
        );
    }
    out.mirror_meta();
    Ok((out, done))
}

/// Rewrites the fresh stock career in the save at `path` into the season of the career type whose database is
/// `season` (`volta` is the player's own Volta bytes): copies the save to `<name>.swofty-pre-start` beside it, rewrites
/// db1 and db2 to the season (db3 stays empty), sets the `Swofty_Career` marker, brings the header's two
/// descriptions and checksums up to date, and restores the copy on any failure. `root` is the data folder (its
/// save backups). A save that already has a career type is refused.
pub fn start(root: &Path, path: &Path, season: &Path, volta: &[u8]) -> Result<Started> {
    let save = saves::read(path)?;
    if career_of(&save)?.career != "stock" {
        return Err(Error::Other(format!(
            "{} already has a career type",
            path.display()
        )));
    }
    let backup = backup_path(path);
    std::fs::copy(path, &backup).map_err(io_err(&backup))?;
    let restore = |e: Error| {
        std::fs::copy(&backup, path).ok();
        e
    };
    let (rewritten, done) =
        rewrite_save(&save, season, volta, &dates::iso(crate::time::now_secs())).map_err(&restore)?;
    saves::write(root, path, &rewritten).map_err(&restore)?;
    let check = || -> Result<()> {
        let back = saves::read(path)?;
        let of = career_of(&back)?;
        let meta = back
            .meta()
            .ok_or_else(|| Error::Other("the rewritten save has no description".into()))?;
        if of.career != done.career || of.year != done.year || meta.day != done.day {
            return Err(Error::Other(
                "the rewritten save doesn't read back as the season".into(),
            ));
        }
        Ok(())
    };
    check().map_err(&restore)?;
    Ok(Started {
        career: done.career,
        year: done.year,
        day: done.day,
        races: done.races,
        backup,
    })
}
