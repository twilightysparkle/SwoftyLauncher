//! F1 Manager 2024's career saves: Unreal SaveGame files (`save0.sav`, `autosave.sav`, ...) in the game's
//! `Saved/SaveGames` folder. Their properties describe the career for the game's load screen: `MetaData` for the
//! career's database and `m_metadataBackup` 0 and 1 for the game's two older copies of it. After the properties
//! come a zero, the stream's size, the three databases' sizes, and one zlib stream holding the three SQLite
//! databases one after another. Each description's `Checksum` is the MD5 of its database.

pub mod career_type;
pub mod gvas;
pub mod look;
#[cfg(test)]
pub(crate) mod tests;

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use md5::{Digest, Md5};
use serde::Serialize;

use self::gvas::{Gvas, Text, Value};
use crate::{Error, Result, io_err};

pub const CAREER_CLASS: &str = "/Script/RaceGame.CareerSaveGame";
/// Where [`write`] keeps the file it replaces, in the data folder.
pub const BACKUPS: &str = "games/f1_manager_24/career-backups";
const SAVE_GAMES: [&str; 3] = ["F1Manager24", "Saved", "SaveGames"];
pub(crate) const META: &str = "MetaData";
const OLDER_META: &str = "m_metadataBackup";
/// The fields of the game's `CareerSaveMetaData` struct (1.11.0) in the order it declares them, with their kinds.
/// The game writes only the fields that differ from their defaults, so a description can leave any of them out: a
/// career saved before the game set its day has no `Day`.
pub(crate) const META_FIELDS: &[(&str, &str)] = &[
    ("Checksum", "StrProperty"),
    ("ExternallyModified", "BoolProperty"),
    ("ExternallyModified_Updated", "BoolProperty"),
    ("Day", "Int64Property"),
    ("Team", "StrProperty"),
    ("TeamID", "Int8Property"),
    ("TrackID", "Int8Property"),
    ("CurrentRace", "Int8Property"),
    ("RacesInSeason", "Int8Property"),
    ("ScenarioType", "Int8Property"),
    ("ScenarioID", "IntProperty"),
    ("DLCID", "StrProperty"),
    ("Category", "StrProperty"),
    ("RaceWeekendInProgress", "BoolProperty"),
    ("SessionInProgress", "BoolProperty"),
    ("WeekendStage", "Int8Property"),
    ("TimeRemaining", "FloatProperty"),
    ("CurrentLap", "Int8Property"),
    ("LapCount", "Int8Property"),
    ("FirstName", "StrProperty"),
    ("LastName", "StrProperty"),
    ("CareerID", "StrProperty"),
    ("RaceSimDifficulty", "StructProperty"),
    ("TeamManagementDifficulty", "StructProperty"),
    ("CustomTeamLogoBase64", "StrProperty"),
];
/// Enough of a save to hold its header and properties.
const PEEK: u64 = 1 << 20;

/// A career save read into memory.
#[derive(Debug, Clone)]
pub struct Save {
    pub gvas: Gvas,
    /// The career's SQLite database.
    pub db: Vec<u8>,
    /// The game's two older copies of the database, written back as they are.
    pub older: [Vec<u8>; 2],
    zero: [u8; 4],
    stream: Vec<u8>,
    streamed: [[u8; 16]; 3],
}

/// What a save's `MetaData` says about its career.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Meta {
    pub checksum: String,
    /// The game day, counted like a spreadsheet date: 45737 is 21 March 2025.
    pub day: i64,
    /// The team's name key, such as `[TeamName_F1_McLaren]`.
    pub team: String,
    pub team_id: i64,
    pub track_id: i64,
    pub current_race: i64,
    pub races_in_season: i64,
    pub first_name: String,
    pub last_name: String,
    pub career_id: String,
}

/// A save in the saves folder.
#[derive(Debug, Clone, Serialize)]
pub struct Listed {
    pub path: PathBuf,
    pub name: String,
    /// Seconds since the Unix epoch.
    pub modified: i64,
    pub size: u64,
    pub meta: Option<Meta>,
    /// The save's career type; none until [`career_type::typed`] reads it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub career: Option<career_type::CareerType>,
}

impl Meta {
    pub(crate) fn of(p: &gvas::Property) -> Option<Self> {
        let text = |name: &str| p.field(name).and_then(Value::str).map(str::to_owned);
        let int = |name: &str| p.field_property(name).and_then(gvas::Property::int);
        Some(Self {
            checksum: text("Checksum")?,
            day: int("Day").unwrap_or_default(),
            team: text("Team").unwrap_or_default(),
            team_id: int("TeamID").unwrap_or_default(),
            track_id: int("TrackID").unwrap_or_default(),
            current_race: int("CurrentRace").unwrap_or_default(),
            races_in_season: int("RacesInSeason").unwrap_or_default(),
            first_name: text("FirstName").unwrap_or_default(),
            last_name: text("LastName").unwrap_or_default(),
            career_id: text("CareerID").unwrap_or_default(),
        })
    }
}

impl Save {
    pub fn parse(bytes: &[u8]) -> Result<Save> {
        let (gvas, end) = Gvas::parse(bytes)?;
        if gvas.header.class != CAREER_CLASS {
            return Err(Error::Other(format!(
                "not a career save (it is a {})",
                gvas.header.class
            )));
        }
        let tail = &bytes[end..];
        let word = |i: usize| -> Result<usize> {
            tail.get(4 + i * 4..8 + i * 4)
                .map(|b| u32::from_le_bytes(b.try_into().expect("4 bytes")) as usize)
                .ok_or_else(|| Error::Other("career save ends before its databases".into()))
        };
        let (packed, sizes) = (word(0)?, [word(1)?, word(2)?, word(3)?]);
        let stream = &tail[20..];
        if stream.len() != packed {
            return Err(Error::Other(format!(
                "career save holds {} bytes of databases where its header says {packed}",
                stream.len()
            )));
        }
        let total: usize = sizes.iter().sum();
        let mut all = Vec::with_capacity(total);
        flate2::read::ZlibDecoder::new(stream)
            .read_to_end(&mut all)
            .map_err(|e| Error::Other(format!("career save's databases don't unpack: {e}")))?;
        if all.len() != total {
            return Err(Error::Other(format!(
                "career save's databases unpack to {} bytes where its header says {total}",
                all.len()
            )));
        }
        let older = all.split_off(sizes[0]);
        let (one, two) = older.split_at(sizes[1]);
        let save = Save {
            zero: tail[..4].try_into().expect("4 bytes"),
            stream: stream.to_vec(),
            streamed: [digest(&all), digest(one), digest(two)],
            older: [one.to_vec(), two.to_vec()],
            db: all,
            gvas,
        };
        Ok(save)
    }

    /// The save's bytes: the stream it was read with when the databases are unchanged, else the databases packed
    /// again with each changed one's checksum set.
    pub fn to_bytes(&self) -> Vec<u8> {
        let now = [digest(&self.db), digest(&self.older[0]), digest(&self.older[1])];
        let mut gvas = self.gvas.clone();
        let stream = match now == self.streamed {
            true => self.stream.clone(),
            false => {
                let slots = [(META, 0), (OLDER_META, 0), (OLDER_META, 1)];
                for ((name, index), (d, was)) in slots.into_iter().zip(now.iter().zip(&self.streamed)) {
                    if d != was
                        && let Some(p) = gvas.get_mut(name, index)
                    {
                        p.set_field("Checksum", Value::Str(Text::new(hex(d))));
                    }
                }
                let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
                [&self.db, &self.older[0], &self.older[1]]
                    .iter()
                    .try_for_each(|d| z.write_all(d))
                    .and_then(|()| z.finish())
                    .expect("compressing into memory")
            }
        };
        let mut out = gvas.to_bytes();
        out.extend_from_slice(&self.zero);
        for n in [
            stream.len(),
            self.db.len(),
            self.older[0].len(),
            self.older[1].len(),
        ] {
            out.extend_from_slice(&(n as u32).to_le_bytes());
        }
        out.extend_from_slice(&stream);
        out
    }

    /// Copies the description fields of `MetaData` to the first older copy's, after both databases changed together.
    pub fn mirror_meta(&mut self) {
        let Some(main) = self.gvas.get(META, 0).cloned() else {
            return;
        };
        for field in [
            "Day",
            "Team",
            "TeamID",
            "TrackID",
            "CurrentRace",
            "RacesInSeason",
            "FirstName",
            "LastName",
        ] {
            let Some(f) = main.field_property(field) else {
                continue;
            };
            let v = f.int().map_or_else(|| f.value.clone(), Value::Int64);
            if let Some(p) = self.gvas.get_mut(OLDER_META, 0) {
                p.put_field(field, v, META_FIELDS);
            }
        }
    }

    /// The career's description for the load screen.
    pub fn meta(&self) -> Option<Meta> {
        self.gvas.get(META, 0).and_then(Meta::of)
    }

    /// Sets a field of the career's description for the load screen: in the field's own kind, or added the way the
    /// game writes it when the description leaves it out (see `META_FIELDS`).
    pub fn set_meta(&mut self, field: &str, value: Value) -> bool {
        self.gvas
            .get_mut(META, 0)
            .is_some_and(|p| p.put_field(field, value, META_FIELDS))
    }
}

fn digest(bytes: &[u8]) -> [u8; 16] {
    Md5::digest(bytes).into()
}

fn hex(d: &[u8; 16]) -> String {
    crate::game_folder::baseline::hex(d)
}

/// Whether F1 Manager 2024 runs on this computer (see [`super::play::running`]). It keeps the career it has loaded
/// in memory, so a save written while it runs is replaced by its next save.
pub fn game_running() -> bool {
    !super::play::running().is_empty()
}

/// Use the selected copy when the editor opens, even when Steam owns a second copy.
pub fn folder_for(game_dir: Option<&Path>) -> Option<PathBuf> {
    match game_dir {
        Some(dir) => super::saved_dir(dir).map(|p| p.join("SaveGames")),
        None => folder(),
    }
}

/// Callers without a selected install keep the Steam preference. Only use an unambiguous Heroic copy.
pub fn folder() -> Option<PathBuf> {
    if cfg!(windows) {
        return std::env::var_os("LOCALAPPDATA").map(|d| in_local(Path::new(&d)));
    }
    let id = swofty_addon::game::F1_MANAGER_24.steam_app_id()?;
    if let Some(prefix) = crate::platform::steam::find_app(id).and_then(|app| app.prefix()) {
        return Some(in_prefix(&prefix));
    }
    use crate::games::heroic;
    let apps = heroic::apps(&heroic::installed_files(), super::play::EXE);
    let [app] = apps.as_slice() else {
        return None;
    };
    super::heroic_saved(app).map(|p| p.join("SaveGames"))
}

/// The saves folder inside a Proton prefix (the folder with `drive_c`).
pub fn in_prefix(prefix: &Path) -> PathBuf {
    in_local(&prefix.join("drive_c/users/steamuser/AppData/Local"))
}

fn in_local(local: &Path) -> PathBuf {
    SAVE_GAMES.iter().fold(local.to_path_buf(), |p, s| p.join(s))
}

/// The career saves in `dir`, newest first; files that aren't career saves are left out.
pub fn list(dir: &Path) -> Vec<Listed> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<Listed> = entries
        .flatten()
        .filter(|e| {
            e.path()
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("sav"))
        })
        .filter_map(|e| {
            let path = e.path();
            let gvas = peek(&path).ok()?;
            (gvas.header.class == CAREER_CLASS).then_some(())?;
            let stat = e.metadata().ok()?;
            Some(Listed {
                name: path.file_stem()?.to_string_lossy().into_owned(),
                modified: stat
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_secs() as i64),
                size: stat.len(),
                meta: gvas.get(META, 0).and_then(Meta::of),
                career: None,
                path,
            })
        })
        .collect();
    out.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.name.cmp(&b.name)));
    out
}

/// The header and properties of the save at `path`, without unpacking its databases.
pub fn peek(path: &Path) -> Result<Gvas> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(PEEK).read_to_end(&mut bytes))
        .map_err(io_err(path))?;
    match Gvas::parse(&bytes) {
        Err(_) if bytes.len() as u64 == PEEK => Gvas::parse(&std::fs::read(path).map_err(io_err(path))?),
        r => r,
    }
    .map(|(g, _)| g)
}

/// The career's description for the load screen in the save at `path`, read without unpacking its databases.
pub fn peek_meta(path: &Path) -> Result<Option<Meta>> {
    peek(path).map(|g| g.get(META, 0).and_then(Meta::of))
}

pub fn read(path: &Path) -> Result<Save> {
    let bytes = std::fs::read(path).map_err(io_err(path))?;
    Save::parse(&bytes).map_err(|e| Error::Other(format!("{}: {e}", path.display())))
}

/// Writes `save` to `path`, after copying the file there into the data folder's [`BACKUPS`]; gives the backup's
/// path, or None when there was no file to keep.
pub fn write(root: &Path, path: &Path, save: &Save) -> Result<Option<PathBuf>> {
    let backup = match path.is_file() {
        true => Some(backup(root, path)?),
        false => None,
    };
    write_kept(path, save)?;
    Ok(backup)
}

/// [`write`] for a repair the player did not ask for: the file keeps the modified time it had, so the save the game
/// opens on Continue, the newest, stays the same one.
pub fn write_aged(root: &Path, path: &Path, save: &Save) -> Result<Option<PathBuf>> {
    let age = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    let backup = write(root, path, save)?;
    if let Some(age) = age {
        std::fs::OpenOptions::new()
            .write(true)
            .open(path)
            .and_then(|f| f.set_modified(age))
            .ok();
    }
    Ok(backup)
}

/// Writes `save` to `path` without keeping the file there, for a save whose earlier version a backup already holds.
pub fn write_kept(path: &Path, save: &Save) -> Result<()> {
    let bytes = save.to_bytes();
    put(path, &bytes)
}

/// Puts the file `from`, such as a backup [`write`] kept, back at `path`.
pub fn restore(from: &Path, path: &Path) -> Result<()> {
    let bytes = std::fs::read(from).map_err(io_err(from))?;
    put(path, &bytes)
}

fn put(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_extension("sav.swofty-tmp");
    std::fs::write(&tmp, bytes).map_err(io_err(&tmp))?;
    std::fs::rename(&tmp, path).map_err(|e| {
        std::fs::remove_file(&tmp).ok();
        io_err(path)(e)
    })
}

/// Copies the save at `path` into the data folder's [`BACKUPS`] as `<time>-<file name>`.
pub fn backup(root: &Path, path: &Path) -> Result<PathBuf> {
    let dir = root.join(BACKUPS);
    std::fs::create_dir_all(&dir).map_err(io_err(&dir))?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let stamp = crate::games::f1_25::saves::backup::stamp(crate::time::now_secs());
    let mut to = dir.join(format!("{stamp}-{name}"));
    let mut n = 1;
    while to.exists() {
        n += 1;
        to = dir.join(format!("{stamp}-{n}-{name}"));
    }
    std::fs::copy(path, &to).map_err(io_err(&to))?;
    Ok(to)
}

/// The backups [`write`] kept, newest first.
pub fn backups(root: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(root.join(BACKUPS)) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();
    out.sort();
    out.reverse();
    out
}
