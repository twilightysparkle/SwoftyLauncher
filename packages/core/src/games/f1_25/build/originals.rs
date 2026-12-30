use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use swofty_formats::erp::MAGIC;
use swofty_formats::gvdb::Gvdb;

use super::GVDB;
use crate::activation::ers;
use crate::game_folder::baseline::{Baseline, Objects};
use crate::install::Game;
use crate::{Error, Result};

/// The recorded originals of the last baseline read, by its path and when it
/// was written: a build looks originals up dozens of times.
type Originals = (
    PathBuf,
    (std::time::SystemTime, u64),
    std::sync::Arc<BTreeMap<String, String>>,
);
static ORIGINALS: std::sync::Mutex<Option<Originals>> = std::sync::Mutex::new(None);

fn originals(data: &Path, game: &Game) -> std::sync::Arc<BTreeMap<String, String>> {
    let path = Baseline::path(data, &game.identity);
    let stamp = std::fs::metadata(&path)
        .and_then(|m| Ok((m.modified()?, m.len())))
        .ok();
    let mut cached = ORIGINALS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((p, s, files)) = cached.as_ref()
        && *p == path
        && Some(*s) == stamp
    {
        return files.clone();
    }
    let files: std::sync::Arc<BTreeMap<String, String>> = std::sync::Arc::new(
        Baseline::load_or_new(data, &game.identity)
            .map(|b| b.files.into_iter().map(|(rel, rec)| (rel, rec.sha256)).collect())
            .unwrap_or_default(),
    );
    *cached = stamp.map(|stamp| (path, stamp, files.clone()));
    files
}

pub fn original(data: &Path, game: &Game, rel: &str) -> PathBuf {
    match originals(data, game).get(rel) {
        Some(sha256) => Objects {
            root: data.join("baseline/objects"),
        }
        .path(sha256),
        None => game.dir.join(rel),
    }
}

/// A car archive the build reads that does not start as an ERP archive does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BadCarArchive {
    pub rel: String,
    /// The damaged file is the launcher's backup of the game file, which the build reads in its place.
    pub backup: bool,
}

/// The car archives that are not ERP archives, by the first bytes of the copy of each that a build reads.
pub fn bad_car_archives(data: &Path, game: &Game) -> Vec<BadCarArchive> {
    let mut rels = Vec::new();
    for teams in [ers::TEAMS, ers::TEAMS_2025] {
        archives_under(&game.dir, teams, &mut rels);
    }
    rels.sort();
    rels.into_iter()
        .filter_map(|rel| {
            let read = original(data, game, &rel);
            let mut head = Vec::with_capacity(MAGIC.len());
            std::fs::File::open(&read)
                .ok()?
                .take(MAGIC.len() as u64)
                .read_to_end(&mut head)
                .ok()?;
            let backup = read != game.dir.join(&rel);
            (head != MAGIC).then_some(BadCarArchive { rel, backup })
        })
        .collect()
}

fn archives_under(game: &Path, rel: &str, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(game.join(rel)) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let child = format!("{rel}/{name}");
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            archives_under(game, &child, out);
        } else if crate::erp::is_archive_name(&name) {
            out.push(child);
        }
    }
}

/// The highest stat id the stock game database gives each team, vehicle and driver table
/// (`row_ids::stock_max_ids`). Empty when the database can't be read.
pub fn stock_max_ids(data: &Path, game: &Game) -> BTreeMap<String, i64> {
    Shipped::new(data, game).max_ids()
}

/// Puts a clean copy of the game file `rel` back where the build found the launcher's own changes of an
/// earlier session in the game's original: the game file when the record of originals holds a stale copy and the
/// game file differs from it, else the newest original backed up for another game build. None when no journal
/// may be open, F1 25 runs or no clean copy is on record.
pub fn heal_stale(data: &Path, game: &Game, rel: &str) -> Result<Option<String>> {
    if !crate::install::Installer::new(data, game)
        .own_journals()?
        .is_empty()
        || crate::platform::process::game_running_in(&game.dir)
    {
        return Ok(None);
    }
    let objects = Objects {
        root: data.join("baseline/objects"),
    };
    let mut baseline = Baseline::load_or_new(data, &game.identity)?;
    let path = game.dir.join(rel);
    let now = crate::game_folder::baseline::sha256_opt(&path)?;
    if let Some(now) = &now
        && crate::game_folder::placed::Placed::load(data)?.wrote(rel, now)
    {
        eprintln!("heal: {rel} is left as it is: the launcher wrote the game folder's copy itself");
        return Ok(None);
    }
    let recorded = baseline.files.get(rel).map(|r| r.sha256.clone());
    let Some(stale) = recorded.clone().or_else(|| now.clone()) else {
        return Ok(None);
    };
    if recorded.is_some() && now.as_ref().is_some_and(|n| *n != stale) {
        let size = std::fs::metadata(&path).map_err(crate::io_err(&path))?.len();
        let sha256 = objects.put_file(&path)?;
        baseline.files.insert(
            rel.to_owned(),
            crate::game_folder::baseline::FileRecord {
                size,
                sha256,
                source: crate::game_folder::baseline::Source::FirstSight,
            },
        );
        baseline.save(data)?;
        return Ok(Some(format!(
            "the recorded original of {rel} held the launcher's changes from an earlier session; the game folder's copy \
             is the original now"
        )));
    }
    let Some((build, clean)) = crate::game_folder::baseline::older_originals(data, &game.identity, rel)
        .into_iter()
        .find(|(_, r)| r.sha256 != stale)
    else {
        return Ok(None);
    };
    objects.restore_to(&clean.sha256, &path)?;
    if recorded.is_some() {
        baseline.files.insert(rel.to_owned(), clean);
        baseline.save(data)?;
    }
    Ok(Some(format!(
        "{rel} in the game folder still held the launcher's changes from an earlier session; put back its original \
         backed up for game build {build}"
    )))
}

#[cfg(test)]
thread_local! {
    pub(super) static SHIPPED_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The game's own database, read and parsed on first use, so the checks of one
/// build share a parse; none when it can't be read.
pub(super) struct Shipped<'a> {
    data: &'a Path,
    game: &'a Game,
    db: std::cell::OnceCell<Option<Gvdb>>,
}

impl<'a> Shipped<'a> {
    pub(super) fn new(data: &'a Path, game: &'a Game) -> Self {
        Self {
            data,
            game,
            db: std::cell::OnceCell::new(),
        }
    }

    pub(super) fn get(&self) -> Option<&Gvdb> {
        self.db
            .get_or_init(|| {
                #[cfg(test)]
                SHIPPED_READS.with(|n| n.set(n.get() + 1));
                std::fs::read(original(self.data, self.game, GVDB))
                    .ok()
                    .and_then(|b| Gvdb::parse(&b).ok())
            })
            .as_ref()
    }

    pub(super) fn max_ids(&self) -> BTreeMap<String, i64> {
        self.get().map(crate::row_ids::stock_max_ids).unwrap_or_default()
    }
}

/// Stops a build whose record of original game files names backups that are
/// gone, and sends the player through the setup again, which starts the record
/// over.
pub(super) fn check_originals(data: &Path, game: &Game) -> Result<()> {
    let objects = Objects {
        root: data.join("baseline/objects"),
    };
    let missing: Vec<String> = originals(data, game)
        .iter()
        .filter(|(_, sha256)| !objects.has(sha256))
        .map(|(rel, _)| rel.clone())
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    crate::game_folder::setup::redo(data)?;
    Err(Error::Other(crate::game_folder::setup::backups_missing(&missing)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_folder::baseline::{FileRecord, Identity, Source};

    #[test]
    fn a_wrong_car_archive_is_told_apart_from_a_wrong_backup_of_one() {
        let root = std::env::temp_dir().join(format!("swofty-bad-cars-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        let data = root.join("data");
        let game = Game {
            dir: root.join("game"),
            user_reg: None,
            identity: Identity {
                build_id: "1".into(),
                exe_sha256: "0".repeat(64),
            },
        };
        let car = |team: &str| format!("{}/{team}/wep/{team}.erp", ers::TEAMS);
        for (team, bytes) in [("good", "ERPKrest"), ("bad", "PK\x03\x04"), ("kept", "ERPKrest")] {
            let path = game.dir.join(car(team));
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        }
        let double = game.dir.join(car("good")).with_file_name("._good.erp");
        std::fs::write(double, [0, 5, 0x16, 7]).unwrap();
        let sha = "f".repeat(64);
        let mut baseline = Baseline::new(&game.identity);
        baseline.files.insert(
            car("kept"),
            FileRecord {
                size: 4,
                sha256: sha.clone(),
                source: Source::FirstSight,
            },
        );
        baseline.save(&data).unwrap();
        let backup = Objects {
            root: data.join("baseline/objects"),
        }
        .path(&sha);
        std::fs::create_dir_all(backup.parent().unwrap()).unwrap();
        std::fs::write(backup, "junk").unwrap();
        assert_eq!(
            bad_car_archives(&data, &game),
            [
                BadCarArchive {
                    rel: car("bad"),
                    backup: false
                },
                BadCarArchive {
                    rel: car("kept"),
                    backup: true
                },
            ]
        );
        std::fs::remove_dir_all(&root).ok();
    }
}
