//! The launcher's command-line program, `swofty`: what the launcher runs for F1 25's Play, and what a game's Steam
//! launch option runs.

use std::path::{Path, PathBuf};

pub const CLI: &str = if cfg!(windows) { "swofty.exe" } else { "swofty" };

/// The CLI beside the running program: the launcher's own, or the CLI itself.
pub fn beside_exe() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|e| Some(e.parent()?.join(CLI)))
}

/// The CLI for the data folder `root`: beside the running program, else in the data folder's `bin/`, else on
/// `PATH`.
pub fn find(root: &Path) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    beside_exe()
        .into_iter()
        .chain([root.join("bin").join(CLI)])
        .chain(std::env::split_paths(&path).map(|d| d.join(CLI)))
        .find(|p| p.is_file())
}

/// Where the CLI should be when [`find`] finds none.
pub fn expected(root: &Path) -> PathBuf {
    beside_exe().unwrap_or_else(|| root.join("bin").join(CLI))
}
