//! Custom Overcooked 2 levels: the folders the in-game editor saves under `levels/mine/<id>/` and the ones
//! downloaded from the levels server under `levels/downloaded/<id>/`, each a `level.json` and its
//! `thumbnail.png`. The launcher reads only the envelope of `level.json`; the layout inside is the core's.

pub mod addons;
pub mod api;
pub mod package;

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use super::addons::GAME_DIR;
use crate::games::Unreadable;
use crate::{Error, Result, io_err};

pub const LEVELS_DIR: &str = "levels";
pub const MINE_DIR: &str = "mine";
pub const DOWNLOADED_DIR: &str = "downloaded";
pub const LEVEL_FILE: &str = "level.json";
pub const THUMBNAIL_FILE: &str = "thumbnail.png";
/// The newest `level.json` schema this launcher reads: 2 lists the level's addons, 1 has none.
pub const SCHEMA: u32 = 2;
pub const MAX_ADDONS: usize = 16;
pub const LEVEL_LIMIT: u64 = 512 * 1024;
pub const THUMBNAIL_LIMIT: u64 = 2 * 1024 * 1024;
pub const ZIP_LIMIT: u64 = 3 * 1024 * 1024;
pub const MAX_PLAYERS: u8 = 4;
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

/// Where a level on this computer came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Origin {
    /// Made in the editor on this computer.
    Mine,
    /// Downloaded from the levels server.
    Downloaded,
}

impl Origin {
    pub fn dir_name(self) -> &'static str {
        match self {
            Self::Mine => MINE_DIR,
            Self::Downloaded => DOWNLOADED_DIR,
        }
    }
}

/// The game level a custom level is built on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Base {
    #[serde(default)]
    pub scene: String,
    #[serde(default)]
    pub title: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Players {
    pub min: u8,
    pub max: u8,
}

impl Default for Players {
    fn default() -> Self {
        Self {
            min: 1,
            max: MAX_PLAYERS,
        }
    }
}

/// The envelope of `level.json`: who made the level, what it is built on and who can play it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Envelope {
    #[serde(default)]
    pub schema: u32,
    #[serde(default)]
    pub game: String,
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub base: Base,
    #[serde(default)]
    pub players: Players,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_limit: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub core: Option<String>,
    /// The addons the level needs loaded, by id and the version the editor had at save.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub addons: Vec<addons::LevelAddon>,
}

/// A level id: 12 lowercase hex characters, made by the editor at the first save.
pub fn valid_id(id: &str) -> bool {
    id.len() == 12
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn refused(why: String) -> Error {
    Error::Other(why)
}

impl Envelope {
    /// The checks every level passes before the launcher lists, plays or uploads it.
    pub fn check(&self) -> Result<()> {
        let game = swofty_addon::game::OVERCOOKED_2.id;
        if !(1..=SCHEMA).contains(&self.schema) {
            return Err(refused(match self.schema > SCHEMA {
                true => format!(
                    "level.json is schema {}, newer than this launcher reads; update the launcher",
                    self.schema
                ),
                false => format!("level.json is schema {}, not 1 to {SCHEMA}", self.schema),
            }));
        }
        if self.game != game {
            return Err(refused(format!("level.json is for {:?}, not {game}", self.game)));
        }
        if !valid_id(&self.id) {
            return Err(refused(format!(
                "{:?} is not a level id: it is 12 lowercase hex characters the editor makes",
                self.id
            )));
        }
        if self.name.trim().is_empty() {
            return Err(refused(format!("level {} has no name", self.id)));
        }
        if self.version == 0 {
            return Err(refused(format!(
                "level {} has no version; save it in the editor again",
                self.id
            )));
        }
        if self.base.scene.trim().is_empty() {
            return Err(refused(format!("level {} names no base kitchen", self.id)));
        }
        let Players { min, max } = self.players;
        if min == 0 || min > max || max > MAX_PLAYERS {
            return Err(refused(format!(
                "level {} is for {min} to {max} players; a level is for 1 to {MAX_PLAYERS}",
                self.id
            )));
        }
        addons::check(&self.id, &self.addons).map_err(refused)?;
        if let Some(core) = &self.core
            && semver::VersionReq::parse(core).is_err()
        {
            return Err(refused(format!(
                "level {} needs Swofty Core {core:?}, which is not a version range",
                self.id
            )));
        }
        Ok(())
    }

    /// The base kitchen's name: its title, else its scene.
    pub fn kitchen(&self) -> &str {
        match self.base.title.trim() {
            "" => &self.base.scene,
            title => title,
        }
    }
}

/// Reads and checks the `level.json` in `dir`.
pub fn read(dir: &Path) -> Result<Envelope> {
    let path = dir.join(LEVEL_FILE);
    let len = std::fs::metadata(&path).map_err(io_err(&path))?.len();
    if len > LEVEL_LIMIT {
        return Err(refused(format!(
            "{} is {len} bytes, over the {LEVEL_LIMIT}-byte limit",
            path.display()
        )));
    }
    let bytes = std::fs::read(&path).map_err(io_err(&path))?;
    parse(&bytes)
}

/// The envelope of the `level.json` text `bytes`, checked.
pub fn parse(bytes: &[u8]) -> Result<Envelope> {
    let envelope: Envelope =
        serde_json::from_slice(bytes).map_err(|e| refused(format!("level.json is not a level: {e}")))?;
    envelope.check()?;
    Ok(envelope)
}

/// Whether `bytes` start as a PNG does.
pub fn is_png(bytes: &[u8]) -> bool {
    bytes.starts_with(PNG)
}

/// The `thumbnail.png` in `dir`: none when it is not there, an error when it is too big or not a PNG.
pub fn thumbnail(dir: &Path) -> Result<Option<PathBuf>> {
    let path = dir.join(THUMBNAIL_FILE);
    let Ok(meta) = std::fs::metadata(&path) else {
        return Ok(None);
    };
    if meta.len() > THUMBNAIL_LIMIT {
        return Err(refused(format!(
            "{} is {} bytes, over the {THUMBNAIL_LIMIT}-byte limit",
            path.display(),
            meta.len()
        )));
    }
    let mut head = [0u8; 8];
    let read = std::fs::File::open(&path)
        .and_then(|mut f| std::io::Read::read_exact(&mut f, &mut head))
        .is_ok();
    if !read || !is_png(&head) {
        return Err(refused(format!("{} is not a PNG", path.display())));
    }
    Ok(Some(path))
}

/// One level on this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Local {
    pub envelope: Envelope,
    pub dir: PathBuf,
    pub origin: Origin,
    pub thumbnail: Option<PathBuf>,
}

impl Local {
    pub fn id(&self) -> &str {
        &self.envelope.id
    }
}

/// The levels of the data folder: `<data>/games/overcooked_2/levels/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Store {
    pub dir: PathBuf,
}

impl Store {
    pub fn new(root: &Path) -> Self {
        Self {
            dir: root.join(GAME_DIR).join(LEVELS_DIR),
        }
    }

    /// The levels beside the addons of `game`.
    pub fn of(game: &super::addons::Store) -> Self {
        Self {
            dir: game.dir.join(LEVELS_DIR),
        }
    }

    pub fn dir_of(&self, origin: Origin) -> PathBuf {
        self.dir.join(origin.dir_name())
    }

    /// Makes the `mine` and `downloaded` folders, so the editor and Open folder find them.
    pub fn ensure(&self) -> Result<()> {
        for origin in [Origin::Mine, Origin::Downloaded] {
            let dir = self.dir_of(origin);
            std::fs::create_dir_all(&dir).map_err(io_err(&dir))?;
        }
        Ok(())
    }

    /// The level in `dir`, read and checked: its folder must be named after its id.
    pub fn open(dir: &Path, origin: Origin) -> Result<Local> {
        let envelope = read(dir)?;
        let named = dir.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        if origin == Origin::Downloaded && named != envelope.id {
            return Err(refused(format!("the folder {named} holds level {}", envelope.id)));
        }
        let thumbnail = thumbnail(dir)?;
        Ok(Local {
            envelope,
            dir: std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf()),
            origin,
            thumbnail,
        })
    }

    /// The levels of one origin by name, and the folders that can't be read.
    pub fn read_origin(&self, origin: Origin) -> (Vec<Local>, Vec<Unreadable>) {
        let mut dirs: Vec<PathBuf> = std::fs::read_dir(self.dir_of(origin))
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir() && !hidden(p))
            .collect();
        dirs.sort();
        let mut levels = Vec::new();
        let mut unreadable = Vec::new();
        for dir in dirs {
            match Self::open(&dir, origin) {
                Ok(level) => levels.push(level),
                Err(e) => unreadable.push(Unreadable {
                    id: dir.file_name().unwrap_or_default().to_string_lossy().into_owned(),
                    reason: e.to_string(),
                }),
            }
        }
        levels.sort_by_key(|l| (l.envelope.name.to_lowercase(), l.envelope.id.clone()));
        (levels, unreadable)
    }

    /// Every level on this computer, mine first, and the folders that can't be read.
    pub fn read(&self) -> (Vec<Local>, Vec<Unreadable>) {
        let (mut levels, mut unreadable) = self.read_origin(Origin::Mine);
        let (downloaded, broken) = self.read_origin(Origin::Downloaded);
        levels.extend(downloaded);
        unreadable.extend(broken);
        (levels, unreadable)
    }

    /// The level `id` of one origin, when it is here and whole.
    pub fn local(&self, origin: Origin, id: &str) -> Option<Local> {
        if !valid_id(id) {
            return None;
        }
        match origin {
            Origin::Mine => self
                .read_origin(Origin::Mine)
                .0
                .into_iter()
                .find(|l| l.envelope.id == id),
            Origin::Downloaded => Self::open(&self.dir_of(origin).join(id), origin).ok(),
        }
    }

    /// The level `id` to play: mine when I made it, else the downloaded copy.
    pub fn find(&self, id: &str) -> Option<Local> {
        self.local(Origin::Mine, id)
            .or_else(|| self.local(Origin::Downloaded, id))
    }

    /// Deletes the downloaded copy of `id`. The levels made here are never deleted by the launcher.
    pub fn remove_download(&self, id: &str) -> Result<()> {
        if !valid_id(id) {
            return Err(refused(format!("{id:?} is not a level id")));
        }
        let dir = self.dir_of(Origin::Downloaded).join(id);
        if !dir.is_dir() {
            return Err(refused(format!("level {id} is not downloaded")));
        }
        super::folders::remove(&dir)
    }

    /// Puts the level zip `bytes` in `downloaded/<id>/`, replacing the copy there. `expected` is the id the server
    /// lists for it.
    pub fn install(&self, bytes: &[u8], expected: Option<&str>) -> Result<Local> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let downloaded = self.dir_of(Origin::Downloaded);
        std::fs::create_dir_all(&downloaded).map_err(io_err(&downloaded))?;
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let staged = format!(".staging-{}-{n}", std::process::id());
        let staging = downloaded.join(&staged);
        let _staging = super::folders::lock(&downloaded, &staged);
        std::fs::remove_dir_all(&staging).ok();
        let placed = package::unpack(bytes, &staging).and_then(|()| {
            let envelope = read(&staging)?;
            thumbnail(&staging)?;
            if let Some(id) = expected
                && id != envelope.id
            {
                return Err(refused(format!(
                    "the server lists level {id}, the download holds {}",
                    envelope.id
                )));
            }
            let dest = downloaded.join(&envelope.id);
            super::folders::swap_in(&staging, &dest)?;
            Self::open(&dest, Origin::Downloaded)
        });
        std::fs::remove_dir_all(&staging).ok();
        placed
    }
}

fn hidden(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.starts_with('.'))
}
