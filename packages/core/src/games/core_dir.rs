//! Where a game's in-game core is: the folder a variable names, the release bundle's `cores/<game>` beside the
//! launcher's `bin/` folder, or the core's folder in a source checkout above the running exe.

use std::path::{Path, PathBuf};

/// `dir` joined with the `/`-separated `rel`, one part at a time, so the path has the system's separators.
pub fn under(dir: &Path, rel: &str) -> PathBuf {
    rel.split('/').fold(dir.to_path_buf(), |p, part| p.join(part))
}

/// The core for the launcher whose exe is `exe`, first match wins: `env`, `bundled` beside the exe's `bin/` folder,
/// then `checkout` in a folder above the exe. A bundled or checkout folder counts when `holds` says it has the
/// core.
pub fn find_for(
    bundled: &str,
    checkout: &str,
    env: Option<PathBuf>,
    exe: Option<&Path>,
    holds: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    if let Some(dir) = env.filter(|d| !d.as_os_str().is_empty()) {
        return Some(dir);
    }
    let exe_dir = exe?.parent()?;
    let bundle = exe_dir
        .ancestors()
        .find(|d| d.file_name().is_some_and(|n| n == "bin"))
        .and_then(Path::parent)
        .unwrap_or(exe_dir);
    let bundled = under(bundle, bundled);
    if holds(&bundled) {
        return Some(bundled);
    }
    exe_dir.ancestors().map(|d| under(d, checkout)).find(|d| holds(d))
}
