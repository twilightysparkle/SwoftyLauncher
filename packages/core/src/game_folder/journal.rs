use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{Result, io_err};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Op {
    ReplaceFile,
    CreateFile,
    CreateDir,
    RegistryOverride,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum State {
    Pending,
    Done,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Entry {
    pub seq: u32,
    pub op: Op,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    pub state: State,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Journal {
    pub schema_version: u32,
    pub id: String,
    pub profile: String,
    pub build_id: String,
    pub entries: Vec<Entry>,
    pub committed: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub session: bool,
    /// Build fingerprint of a successful session intentionally left installed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retained_build: Option<String>,
    /// The addons a session's build was made with, each at the version then installed.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub addons: BTreeMap<String, String>,
    /// The game folder the entries' paths are in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game: Option<PathBuf>,
    #[serde(skip)]
    pub file: PathBuf,
}

impl Journal {
    pub fn dir(data: &Path) -> PathBuf {
        data.join("state/journal")
    }

    pub fn create(data: &Path, profile: &str, build_id: &str, session: bool) -> Result<Self> {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let id = format!("{n:x}-{}", std::process::id());
        let file = Self::dir(data).join(format!("{id}.json"));
        let j = Self {
            schema_version: 1,
            id,
            profile: profile.into(),
            build_id: build_id.into(),
            entries: Vec::new(),
            committed: false,
            session,
            retained_build: None,
            addons: BTreeMap::new(),
            game: None,
            file,
        };
        j.save()?;
        Ok(j)
    }

    /// When the journal was created, in unix milliseconds: the start of its id.
    pub fn created_ms(&self) -> Option<i64> {
        let nanos = u128::from_str_radix(self.id.split('-').next()?, 16).ok()?;
        i64::try_from(nanos / 1_000_000).ok().filter(|ms| *ms > 0)
    }

    pub fn open(data: &Path) -> Result<Vec<Self>> {
        let dir = Self::dir(data);
        let mut out = Vec::new();
        let Ok(rd) = std::fs::read_dir(&dir) else {
            return Ok(out);
        };
        let mut paths: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "json"))
            .collect();
        paths.sort();
        for p in paths {
            if let crate::Loaded::Found(mut j) = crate::load_json::<Self>(&p)? {
                j.file = p;
                out.push(j);
            }
        }
        Ok(out)
    }

    /// Whether the copy it was written for is gone for now, as on an unplugged or dead drive: not even the
    /// folder that held it is there. Its journal stays, and blocks nothing.
    pub fn out_of_reach(&self) -> bool {
        self.game.as_deref().is_some_and(|was| {
            !was.join(crate::GAME_EXE).is_file() && !was.parent().is_some_and(Path::is_dir)
        })
    }

    /// Whether `dir` holds a file this journal added, other than at the paths in `but`: the game folder was moved
    /// there with the mods in it.
    pub fn added_files_in(&self, dir: &Path, but: &std::collections::BTreeSet<String>) -> bool {
        self.entries.iter().any(|e| {
            e.op == Op::CreateFile
                && e.after.is_some()
                && !but.contains(&crate::game_folder::placed::key(&e.path))
                && crate::game_folder::baseline::sha256_opt(&dir.join(&e.path))
                    .ok()
                    .flatten()
                    == e.after
        })
    }

    /// Gives the journals of `from` that are [`out_of_reach`](Self::out_of_reach) the profile's new name, or none
    /// when it was deleted, so their rollback later names no profile that isn't there.
    pub fn follow_profile(data: &Path, from: &str, to: &str) -> Result<()> {
        for mut j in Self::open(data)? {
            if j.profile == from && j.out_of_reach() {
                j.profile = to.to_owned();
                j.save()?;
            }
        }
        Ok(())
    }

    /// Where [`Journal::retire_leftovers`] keeps what it takes out of [`Journal::dir`].
    pub fn retired_dir(data: &Path) -> PathBuf {
        data.join("state/journal-damaged")
    }

    /// Deletes the temporary files that journal writes which stopped left behind. Only under the session lock,
    /// which every writer of a journal holds. No such file is the only record of a change: an install writes
    /// its journal, with every step, under the journal's own name before it changes a game file.
    pub fn remove_temporaries(data: &Path) -> Result<()> {
        for path in Self::others(data)? {
            if path.extension().is_some_and(|x| x == "tmp") {
                std::fs::remove_file(&path).map_err(io_err(&path))?;
            }
        }
        Ok(())
    }

    /// The files in the journal folder that are no journal.
    fn others(data: &Path) -> Result<Vec<PathBuf>> {
        let dir = Self::dir(data);
        let entries = match std::fs::read_dir(&dir) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            r => r.map_err(io_err(&dir))?,
        };
        let mut others = Vec::new();
        for entry in entries {
            let path = entry.map_err(io_err(&dir))?.path();
            if path.is_file() && path.extension().is_none_or(|x| x != "json") {
                others.push(path);
            }
        }
        Ok(others)
    }

    /// Moves the damaged and unreadable copies in the journal folder to [`Journal::retired_dir`]. Only for after
    /// a restore that left nothing: until then such a copy says that something may still be applied, and keeps
    /// old backups from going.
    pub fn retire_damaged(data: &Path) -> Result<()> {
        let to = Self::retired_dir(data);
        for path in Self::others(data)? {
            if path.extension().is_none_or(|x| x != "tmp") {
                std::fs::create_dir_all(&to).map_err(io_err(&to))?;
                crate::move_file(&path, &to.join(path.file_name().expect("a listed file")))?;
            }
        }
        Ok(())
    }

    /// Whether a journal was damaged or unreadable and set aside, now or in an earlier start.
    pub fn any_damaged(data: &Path) -> Result<bool> {
        let dir = Self::dir(data);
        let entries = match std::fs::read_dir(&dir) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            r => r.map_err(crate::io_err(&dir))?,
        };
        for e in entries {
            let name = e.map_err(crate::io_err(&dir))?.file_name();
            let name = name.to_string_lossy();
            if [crate::DAMAGED_SUFFIX, crate::UNREADABLE_SUFFIX]
                .iter()
                .any(|s| name.contains(s))
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub fn save(&self) -> Result<()> {
        crate::write_json(&self.file, self)
    }

    /// Record every step of an install as pending, in one flushed write,
    /// before the first of them starts. A crash at any point then leaves all
    /// of them on disk: a rollback treats a pending step exactly as done while
    /// its file holds what was written, and a step that never started has
    /// nothing to undo. One write keeps an install of thousands of files from
    /// rewriting the whole journal once per file.
    pub fn begin_all(
        &mut self,
        steps: impl IntoIterator<Item = (Op, String, Option<String>, Option<String>)>,
    ) -> Result<()> {
        for (op, path, before, after) in steps {
            self.entries.push(Entry {
                seq: self.entries.len() as u32,
                op,
                path,
                before,
                after,
                state: State::Pending,
            });
        }
        self.save()
    }

    /// Mark entry `i` finished. It reaches the disk with the
    /// [`commit`](Self::commit); a crash before then leaves it pending.
    pub fn done(&mut self, i: usize) -> Result<()> {
        self.entries[i].state = State::Done;
        Ok(())
    }

    pub fn commit(&mut self) -> Result<()> {
        self.committed = true;
        self.save()
    }

    pub fn close(self) -> Result<()> {
        std::fs::remove_file(&self.file).map_err(io_err(&self.file))
    }
}
