//! Which `F1Manager24.exe` builds Swofty Std native knows, and what works on each: the versions of the native
//! database (`native/f1m/re/db/builds/`, written into `build_table.rs` by `native/f1m/tools/support.py`), each a
//! distribution (Steam, Epic) and game version with the capabilities whose rows all resolve on it.
//!
//! [`check`] identifies an exe by its size and PE link timestamp, as F1 25's `build_support` does, so a details view
//! never hashes 500 MB; the loader still checks the SHA-256 before it does anything, and callers that already have
//! it ([`super::native::exe_sha256`]) use [`by_sha`]. A build the table lacks is [`Support::Unsupported`], and on it
//! every native capability is unavailable. Nothing here refuses to start the game.

use std::collections::HashMap;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use super::build_table::BUILDS;

/// A build of the native database.
#[derive(Debug, PartialEq, Eq)]
pub struct KnownBuild {
    pub sha256: &'static str,
    /// `Steam` or `Epic`.
    pub distribution: &'static str,
    pub version: &'static str,
    pub size: u64,
    pub pe_timestamp: u32,
    /// The exe's `SizeOfImage`, 0 where the database does not have it; with the PE timestamp it names the image of a
    /// copy whose file differs (re-signed, injected).
    pub image_size: u32,
    /// The capabilities every row of which resolves on this build, in the core's order.
    pub capabilities: &'static [&'static str],
    /// Whether the core can write another player's race into this build (`race.puppet.writes`), which a room's live race
    /// weekends need.
    pub live_weekends: bool,
}

impl KnownBuild {
    /// `Steam 1.11.0`.
    pub fn label(&self) -> String {
        format!("{} {}", self.distribution, self.version)
    }

    pub fn has(&self, capability: &str) -> bool {
        self.capabilities.contains(&capability)
    }
}

pub fn builds() -> &'static [KnownBuild] {
    BUILDS
}

/// The build with this SHA-256 (any case).
pub fn by_sha(sha256: &str) -> Option<&'static KnownBuild> {
    BUILDS.iter().find(|b| b.sha256.eq_ignore_ascii_case(sha256))
}

/// The build with this exe size and PE timestamp.
pub fn by_identity(size: u64, pe_timestamp: u32) -> Option<&'static KnownBuild> {
    BUILDS
        .iter()
        .find(|b| b.size == size && b.pe_timestamp == pe_timestamp)
}

/// The build whose image (`SizeOfImage` and PE timestamp) this is, whatever the file's hash and size.
pub fn by_image(image_size: u32, pe_timestamp: u32) -> Option<&'static KnownBuild> {
    BUILDS
        .iter()
        .find(|b| b.image_size != 0 && b.image_size == image_size && b.pe_timestamp == pe_timestamp)
}

pub fn image_identity(exe: &Path) -> Option<(u32, u32)> {
    let mut file = BufReader::new(std::fs::File::open(exe).ok()?);
    let size = swofty_formats::pe::size_of_image(&mut file).ok()?;
    let stamp = swofty_formats::pe::timestamp(&mut file).ok()?;
    Some((size, stamp))
}

pub fn identity(exe: &Path) -> Option<(u64, u32)> {
    let size = std::fs::metadata(exe).ok()?.len();
    let stamp = swofty_formats::pe::timestamp(&mut BufReader::new(std::fs::File::open(exe).ok()?)).ok()?;
    Some((size, stamp))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Support {
    Supported {
        /// `Steam 1.11.0`.
        version: String,
        /// `Steam` or `Epic`.
        distribution: &'static str,
        capabilities: &'static [&'static str],
        /// [`KnownBuild::live_weekends`].
        live_weekends: bool,
    },
    Unsupported,
    Unreadable,
}

impl Support {
    pub fn of(build: &KnownBuild) -> Self {
        Self::Supported {
            version: build.label(),
            distribution: build.distribution,
            capabilities: build.capabilities,
            live_weekends: build.live_weekends,
        }
    }

    /// Whether this copy is a known Epic Games build.
    pub fn is_epic(&self) -> bool {
        matches!(
            self,
            Self::Supported {
                distribution: "Epic",
                ..
            }
        )
    }

    /// Whether `capability` works on this copy; false on a build the database lacks or an exe that can't be read.
    pub fn has(&self, capability: &str) -> bool {
        matches!(self, Self::Supported { capabilities, .. } if capabilities.contains(&capability))
    }

    /// Whether a room's race weekends can be live on this copy.
    pub fn live_weekends(&self) -> bool {
        matches!(
            self,
            Self::Supported {
                live_weekends: true,
                ..
            }
        )
    }

    /// `Steam 1.11.0`, `Epic 1.10.0` or `unknown build`.
    pub fn label(&self) -> String {
        match self {
            Self::Supported { version, .. } => version.clone(),
            Self::Unsupported | Self::Unreadable => "unknown build".to_owned(),
        }
    }
}

type Stamp = (u64, Option<SystemTime>);
static SEEN: Mutex<Option<HashMap<PathBuf, (Stamp, Support)>>> = Mutex::new(None);

pub fn check(exe: &Path) -> Support {
    let Ok(meta) = std::fs::metadata(exe) else {
        return Support::Unreadable;
    };
    let stamp = (meta.len(), meta.modified().ok());
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((s, support)) = seen.as_ref().and_then(|m| m.get(exe))
        && *s == stamp
    {
        return support.clone();
    }
    let support = match std::fs::File::open(exe)
        .ok()
        .and_then(|f| swofty_formats::pe::timestamp(&mut BufReader::new(f)).ok())
    {
        None => Support::Unreadable,
        Some(t) => by_identity(meta.len(), t).map_or(Support::Unsupported, Support::of),
    };
    seen.get_or_insert_with(HashMap::new)
        .insert(exe.to_path_buf(), (stamp, support.clone()));
    support
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exe(stamp: u32) -> Vec<u8> {
        let mut out = vec![0; 0x200];
        out[..2].copy_from_slice(b"MZ");
        out[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        out[0x80..0x84].copy_from_slice(b"PE\0\0");
        out[0x88..0x8c].copy_from_slice(&stamp.to_le_bytes());
        out
    }

    #[test]
    fn steam_and_epic_are_known_builds_with_their_own_capabilities() {
        let steam = by_sha("1198FEB7B1F39653FE51F04C9B0ACB4D125A67D0E8BA6BDA1FA353B3368AB356").unwrap();
        assert_eq!(steam.label(), "Steam 1.11.0");
        assert!(steam.has("track.slots") && steam.has("race.control") && steam.has("career.humans"));
        let epic = by_identity(486_163_456, 1_732_564_587).unwrap();
        assert_eq!(epic.label(), "Epic 1.10.0");
        assert!(
            epic.has("game")
                && epic.has("track.ai_base")
                && epic.has("track.slots")
                && !epic.has("career.live")
        );
        let current = by_identity(440_031_232, 1_739_472_822).unwrap();
        assert_eq!(current.label(), "Epic 1.11.0");
        assert!(
            current.has("game")
                && current.has("track.slots")
                && current.has("career.live")
                && current.has("race.read")
        );
        assert!(check(Path::new("/nonexistent/F1Manager24.exe")) == Support::Unreadable);
        assert!(Support::of(steam).live_weekends() && !Support::of(epic).live_weekends());
        assert!(!Support::Unsupported.live_weekends());
        assert!(Support::of(current).is_epic() && !Support::of(steam).is_epic());
        assert!(by_sha("00").is_none() && by_identity(553_445_376, 1).is_none());
    }

    #[test]
    fn every_build_is_distinct_and_its_capabilities_are_the_cores() {
        for (i, a) in BUILDS.iter().enumerate() {
            for b in &BUILDS[i + 1..] {
                assert_ne!(a.sha256, b.sha256);
                assert_ne!((a.size, a.pe_timestamp), (b.size, b.pe_timestamp));
            }
            assert!(
                a.capabilities
                    .iter()
                    .all(|c| super::super::native::CAPABILITIES.contains(c))
            );
        }
    }

    #[test]
    fn an_unknown_exe_is_unsupported_and_a_missing_one_is_unreadable() {
        let dir = std::env::temp_dir().join(format!("swofty-f1m-build-support-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("F1Manager24.exe");
        std::fs::write(&path, exe(1_800_000_000)).unwrap();
        let support = check(&path);
        assert_eq!(support, Support::Unsupported);
        assert!(!support.has("game"));
        assert_eq!(support.label(), "unknown build");
        assert_eq!(check(&dir.join("none.exe")), Support::Unreadable);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_supported_build_answers_per_capability() {
        let support = Support::of(by_identity(486_163_456, 1_732_564_587).unwrap());
        assert!(support.has("game") && !support.has("race.read"));
        assert_eq!(support.label(), "Epic 1.10.0");
    }
}
