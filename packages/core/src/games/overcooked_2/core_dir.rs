//! Where the Swofty Core for Overcooked 2 is: the core lane's `dist/` folder, in the release bundle or a source
//! checkout.

use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::{Error, Result};

pub const ENV: &str = "SWOFTY_OC2_CORE_DIR";
/// Beside the launcher's `bin/` folder in the release bundle.
pub const BUNDLED: &str = "cores/overcooked_2";
/// In a source checkout, found walking up from the running exe.
pub const CHECKOUT: &str = "games/overcooked_2/dist";
pub const TARGET_ASSEMBLY: &str = "core/Swofty.Overcooked2.Core.dll";
pub const DOORSTOP_LINUX: &str = "doorstop/linux_x64/libdoorstop.so";
/// Doorstop for the 32-bit Windows build, the one Steam ships.
pub const DOORSTOP_WINDOWS_X86: &str = "doorstop/windows_x86/winhttp.dll";
/// Doorstop for a 64-bit Windows build.
pub const DOORSTOP_WINDOWS_X64: &str = "doorstop/windows_x64/winhttp.dll";

/// The versions in the core's `core.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Versions {
    #[serde(default)]
    pub core: Option<String>,
    #[serde(default)]
    pub std: Option<String>,
    #[serde(default)]
    pub harmony: Option<String>,
    #[serde(default)]
    pub doorstop: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoreDir(pub PathBuf);

/// `dir` joined with the `/`-separated `rel`, one part at a time, so the path has the system's separators.
fn under(dir: &Path, rel: &str) -> PathBuf {
    rel.split('/').fold(dir.to_path_buf(), |p, part| p.join(part))
}

impl CoreDir {
    pub fn target_assembly(&self) -> PathBuf {
        under(&self.0, TARGET_ASSEMBLY)
    }

    pub fn doorstop_linux(&self) -> PathBuf {
        under(&self.0, DOORSTOP_LINUX)
    }

    /// The `winhttp.dll` for a Windows exe of `bits`: Windows only loads a DLL built for the exe's own.
    pub fn doorstop_windows(&self, bits: super::launch::Bits) -> PathBuf {
        match bits {
            super::launch::Bits::X86 => under(&self.0, DOORSTOP_WINDOWS_X86),
            super::launch::Bits::X64 => under(&self.0, DOORSTOP_WINDOWS_X64),
        }
    }

    pub fn versions(&self) -> Versions {
        crate::read_json(&self.0.join("core.json")).unwrap_or_default()
    }

    /// A folder holds the core when it has the target assembly.
    pub fn holds_core(dir: &Path) -> bool {
        under(dir, TARGET_ASSEMBLY).is_file()
    }
}

/// The core for the launcher whose exe is `exe`, first match wins: [`ENV`], [`BUNDLED`] beside the exe's `bin/`
/// folder, then [`CHECKOUT`] in a folder above the exe.
pub fn find_for(env: Option<PathBuf>, exe: Option<&Path>) -> Option<CoreDir> {
    if let Some(dir) = env.filter(|d| !d.as_os_str().is_empty()) {
        return Some(CoreDir(dir));
    }
    let exe_dir = exe?.parent()?;
    let bundle = exe_dir
        .ancestors()
        .find(|d| d.file_name().is_some_and(|n| n == "bin"))
        .and_then(Path::parent)
        .unwrap_or(exe_dir);
    let bundled = under(bundle, BUNDLED);
    if CoreDir::holds_core(&bundled) {
        return Some(CoreDir(bundled));
    }
    exe_dir
        .ancestors()
        .map(|d| under(d, CHECKOUT))
        .find(|d| CoreDir::holds_core(d))
        .map(CoreDir)
}

/// The core for this launcher.
pub fn find() -> Option<CoreDir> {
    let exe = std::env::current_exe().ok();
    find_for(std::env::var_os(ENV).map(PathBuf::from), exe.as_deref())
}

/// [`find`], or why Play can't start the game modded.
pub fn require() -> Result<CoreDir> {
    let core = find().ok_or_else(|| {
        Error::Other(format!(
            "the Swofty Core for Overcooked 2 is not installed with this launcher ({BUNDLED} is missing); set {ENV} to its folder"
        ))
    })?;
    if !CoreDir::holds_core(&core.0) {
        return Err(Error::Other(format!(
            "{} has no {TARGET_ASSEMBLY}; it is not a Swofty Core for Overcooked 2 folder",
            core.0.display()
        )));
    }
    Ok(core)
}
