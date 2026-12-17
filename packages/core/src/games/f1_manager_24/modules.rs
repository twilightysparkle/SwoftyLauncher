//! The modules loaded in the running F1 Manager 2024, kept in the session folder as `modules.log` for Send Logs: which
//! `version.dll` the game loaded (the copy the launcher placed in Win64, or the system's), whether the core is mapped,
//! and the modules that belong to neither the game nor Windows (overlays, injectors, antivirus hooks). Read-only and
//! local; it is how a game that never loaded the loader is told apart from one that loaded something else.

use std::path::Path;
use std::time::Duration;

use super::native::{CORE, LOADER};
use crate::games::f1_25::loader_check::{manager_evidence, process_modules};

/// When, after the game process appears, its modules are first listed and listed again.
pub const FIRST: Duration = Duration::from_secs(10);
pub const SECOND: Duration = Duration::from_secs(60);
/// How often the latest look is replaced after that, and for how long.
const EVERY: Duration = Duration::from_secs(120);
const MAX_WATCH: Duration = Duration::from_secs(3 * 3600);
pub const FILE: &str = "modules.log";
/// What [`report`] says of a `version.dll` Windows loaded from its own folder instead of the game's.
pub const SYSTEM_PROXY: &str = "(the system's)";
const MAX_OTHERS: usize = 40;

fn name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

fn under(path: &str, dir: &str) -> bool {
    let dir = dir
        .trim_end_matches(['\\', '/'])
        .to_ascii_lowercase()
        .replace('/', "\\");
    let path = path.to_ascii_lowercase().replace('/', "\\");
    !dir.is_empty() && path.starts_with(&format!("{dir}\\"))
}

/// The report for the module `paths` of a game whose exe folder is `win64`, with `windows` the system folder.
pub fn report(paths: &[String], win64: &str, windows: Option<&str>) -> String {
    let mut out = format!("{} modules loaded\n", paths.len());
    let versions: Vec<&String> = paths
        .iter()
        .filter(|p| name(p).eq_ignore_ascii_case(LOADER))
        .collect();
    if versions.is_empty() {
        out.push_str("version.dll: not loaded\n");
    }
    for v in versions {
        let from = if under(v, win64) {
            "the game's Win64 folder"
        } else if windows.is_some_and(|w| under(v, w)) {
            "the system's"
        } else {
            "somewhere else"
        };
        out.push_str(&format!("version.dll: {v} ({from})\n"));
    }
    match paths.iter().find(|p| name(p).eq_ignore_ascii_case(CORE)) {
        Some(core) => out.push_str(&format!("{CORE}: mapped, {core}\n")),
        None => out.push_str(&format!("{CORE}: not mapped\n")),
    }
    let mut others: Vec<&String> = paths
        .iter()
        .filter(|p| !under(p, win64) && !windows.is_some_and(|w| under(p, w)))
        .collect();
    others.sort_by_key(|p| p.to_ascii_lowercase());
    others.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    out.push_str(&format!(
        "{} modules from neither the game folder nor Windows\n",
        others.len()
    ));
    for p in others.iter().take(MAX_OTHERS) {
        out.push_str(&format!("  {p}\n"));
    }
    out
}

/// The game's own exe the evidence line `running exe:` names, against the folder the launcher staged `version.dll` in:
/// a game started from another copy never loads the staged proxy.
pub fn exe_line(evidence: &[String], win64: &str) -> Option<String> {
    let path = evidence.iter().find_map(|l| l.strip_prefix("running exe: "))?;
    if path.starts_with("not read") || path.starts_with("process not opened") {
        return None;
    }
    Some(if under(path, win64) {
        format!("the running exe is in the folder where version.dll was staged: {path}")
    } else {
        format!("the running exe is NOT in the folder where version.dll was staged ({win64}): {path}")
    })
}

/// What the staged proxy and the loader's log look like on disk.
fn files_line(win64: &Path, saved: Option<&Path>) -> String {
    let proxy = win64.join(LOADER);
    let hash = crate::game_folder::baseline::sha256_file(&proxy)
        .map_or_else(|e| format!("not read ({e})"), |h| h[..12].to_owned());
    let size = std::fs::metadata(&proxy).map_or(0, |m| m.len());
    let loader_log = saved
        .map(|d| d.join("Swofty").join("loader.log"))
        .and_then(|l| std::fs::metadata(l).ok())
        .map_or("none".to_owned(), |m| format!("{} bytes", m.len()));
    format!("staged version.dll: {size} bytes, sha256 {hash}; loader.log: {loader_log}\n")
}

/// One look at the running game `pid`, headed `label`; None when the process is gone.
pub fn snapshot(label: &str, win64: &Path, saved: Option<&Path>, pid: u32) -> Option<String> {
    let paths = process_modules(pid);
    if paths.as_ref().is_err_and(|why| why.contains("error 87")) {
        return None;
    }
    let evidence = manager_evidence(pid);
    let win = win64.to_string_lossy();
    let mut text = format!("== {label} ==\n");
    match paths {
        Ok(paths) => text.push_str(&report(&paths, &win, std::env::var("SystemRoot").ok().as_deref())),
        Err(why) => text.push_str(&format!("modules not listed: {why}\n")),
    }
    if let Some(line) = exe_line(&evidence, &win) {
        text.push_str(&line);
        text.push('\n');
    }
    for line in evidence {
        text.push_str(&line);
        text.push('\n');
    }
    text.push_str(&files_line(win64, saved));
    Some(text)
}

/// Keeps `modules.log` in `session` while the game `pid` runs: a snapshot at [`FIRST`] and [`SECOND`] after it started,
/// then the latest while it lives, replaced each [`EVERY`] so the file holds the last look before it closed. A process
/// that is gone by then (it closed at its start) leaves what the launcher could still read, which says so.
pub fn watch(win64: &Path, session: &Path, pid: u32, saved: Option<std::path::PathBuf>) {
    if !cfg!(windows) {
        return;
    }
    let win64 = win64.to_path_buf();
    let file = session.join(FILE);
    std::thread::spawn(move || {
        let started = std::time::Instant::now();
        let mut kept = String::new();
        let mut last = String::new();
        let mut at = Duration::ZERO;
        let mut next = FIRST;
        loop {
            std::thread::sleep(next.saturating_sub(at));
            at = next;
            let label = format!("{} s after the game started", at.as_secs());
            match snapshot(&label, &win64, saved.as_deref(), pid) {
                Some(text) if at <= SECOND => kept.push_str(&text),
                Some(text) => last = text,
                None => {
                    kept.push_str(&format!("== {label} ==\nthe game process was gone\n"));
                    break;
                }
            }
            std::fs::write(&file, format!("{kept}{last}")).ok();
            next = if at < SECOND { SECOND } else { at + EVERY };
            if started.elapsed() > MAX_WATCH {
                break;
            }
        }
        std::fs::write(&file, format!("{kept}{last}")).ok();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIN64: &str = r"S:\steamapps\common\F1 Manager 2024\F1Manager24\Binaries\Win64";

    fn p(rest: &str) -> String {
        format!("{WIN64}\\{rest}")
    }

    #[test]
    fn the_proxy_in_win64_and_the_core_are_named() {
        let paths = vec![
            p("F1Manager24.exe"),
            p("version.dll"),
            p(r"swofty\native\swofty_std.dll"),
            r"C:\Windows\System32\kernel32.dll".to_owned(),
        ];
        let text = report(&paths, WIN64, Some(r"C:\Windows"));
        assert!(text.contains("(the game's Win64 folder)"), "{text}");
        assert!(text.contains("swofty_std.dll: mapped"), "{text}");
        assert!(text.contains("0 modules from neither"), "{text}");
    }

    #[test]
    fn a_system_proxy_and_an_overlay_are_told_apart() {
        let paths = vec![
            p("F1Manager24.exe"),
            r"C:\Windows\System32\version.dll".to_owned(),
            r"C:\Program Files\RivaTuner\RTSSHooks64.dll".to_owned(),
        ];
        let text = report(&paths, WIN64, Some(r"C:\Windows"));
        assert!(text.contains("(the system's)"), "{text}");
        assert!(text.contains("swofty_std.dll: not mapped"), "{text}");
        assert!(text.contains("1 modules from neither"), "{text}");
        assert!(text.contains("RTSSHooks64.dll"), "{text}");
    }

    #[test]
    fn the_running_exe_is_compared_with_the_staged_folder() {
        let here = vec![format!("running exe: {}", p("F1Manager24.exe"))];
        assert!(
            exe_line(&here, WIN64)
                .unwrap()
                .contains("is in the folder where version.dll was staged")
        );
        let elsewhere = vec![r"running exe: D:\Other\F1Manager24\Binaries\Win64\F1Manager24.exe".to_owned()];
        assert!(exe_line(&elsewhere, WIN64).unwrap().contains("NOT in the folder"));
        assert!(exe_line(&["running exe: not read (Windows 5)".to_owned()], WIN64).is_none());
    }

    #[test]
    fn no_version_dll_is_said_so() {
        let text = report(&[p("F1Manager24.exe")], WIN64, None);
        assert!(text.contains("version.dll: not loaded"), "{text}");
    }
}
