//! State files (`<data>/render/jobs/<addon>/<job>.state`): what the launcher tells the core about a job.

use serde::{Deserialize, Serialize};
use std::io::{self, Write};
use std::path::Path;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Queued,
    Rendering,
    Done,
    Failed,
    Unavailable,
}

impl Phase {
    pub fn text(self) -> &'static str {
        match self {
            Phase::Queued => "queued",
            Phase::Rendering => "rendering",
            Phase::Done => "done",
            Phase::Failed => "failed",
            Phase::Unavailable => "unavailable",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    pub state: Phase,
    /// Frames written so far.
    pub frame: u32,
    /// 0 until the page's `prepare` answered.
    pub frames: u32,
    /// The pack's absolute path as the game sees it, only when done.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pack: Option<String>,
    /// A short reason, only when failed or unavailable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Writes `state` to `<path>.part` and renames it over `path`. The rename is tried a few times, as the core may
/// have the file open for a moment on Windows.
pub fn write(path: &Path, state: &State) -> io::Result<()> {
    let mut part = path.as_os_str().to_os_string();
    part.push(".part");
    let part = std::path::PathBuf::from(part);
    let text = serde_json::to_vec(state).map_err(io::Error::other)?;
    let mut file = crate::file::create_fresh(&part, false)?;
    file.write_all(&text)?;
    drop(file);
    let mut tries = 0;
    loop {
        match std::fs::rename(&part, path) {
            Ok(()) => return Ok(()),
            Err(e) if tries >= 4 => {
                let _ = std::fs::remove_file(&part);
                return Err(e);
            }
            Err(_) => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
}

pub fn read(path: &Path) -> Option<State> {
    let bytes = std::fs::read(path).ok()?;
    if bytes.len() > 64 * 1024 {
        return None;
    }
    serde_json::from_slice(&bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_state_file_has_the_contracts_fields() {
        let done = State {
            state: Phase::Done,
            frame: 980,
            frames: 980,
            pack: Some("Z:\\data\\cache\\render\\a\\b.swseq".into()),
            error: None,
        };
        let text = serde_json::to_string(&done).unwrap();
        assert_eq!(
            text,
            r#"{"state":"done","frame":980,"frames":980,"pack":"Z:\\data\\cache\\render\\a\\b.swseq"}"#
        );
        let failed = State {
            state: Phase::Failed,
            frame: 3,
            frames: 0,
            pack: None,
            error: Some("waited too long".into()),
        };
        assert_eq!(
            serde_json::to_string(&failed).unwrap(),
            r#"{"state":"failed","frame":3,"frames":0,"error":"waited too long"}"#
        );
    }

    #[test]
    fn a_state_file_is_replaced_whole() {
        let dir = crate::testing::TempDir::new("state");
        let path = dir.path().join("x.state");
        let queued = State {
            state: Phase::Queued,
            frame: 0,
            frames: 0,
            pack: None,
            error: None,
        };
        write(&path, &queued).unwrap();
        assert_eq!(read(&path), Some(queued.clone()));
        let rendering = State {
            state: Phase::Rendering,
            frame: 12,
            frames: 980,
            ..queued
        };
        write(&path, &rendering).unwrap();
        assert_eq!(read(&path), Some(rendering));
        assert!(!dir.path().join("x.state.part").exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_at_the_part_is_never_written_through() {
        let dir = crate::testing::TempDir::new("state-link");
        let outside = dir.path().join("outside.txt");
        std::fs::write(&outside, "keep").unwrap();
        let path = dir.path().join("x.state");
        std::os::unix::fs::symlink(&outside, dir.path().join("x.state.part")).unwrap();
        let queued = State {
            state: Phase::Queued,
            frame: 0,
            frames: 0,
            pack: None,
            error: None,
        };
        write(&path, &queued).unwrap();
        assert_eq!(read(&path), Some(queued));
        assert_eq!(std::fs::read_to_string(&outside).unwrap(), "keep");
        assert!(!crate::file::is_link(&path));
    }
}
