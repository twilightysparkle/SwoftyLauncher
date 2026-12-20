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
const MAX_BEFORE: usize = 60;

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
    let ours = |p: &&String| under(p, win64);
    let theirs = paths
        .iter()
        .position(|p| name(p).eq_ignore_ascii_case(LOADER) && !ours(&p));
    if let Some(at) = theirs {
        let before: Vec<&str> = paths[..at]
            .iter()
            .skip(1)
            .map(|p| name(p))
            .take(MAX_BEFORE)
            .collect();
        out.push_str(&format!(
            "loaded before the system version.dll ({at} modules, the game's exe first): {}\n",
            before.join(", ")
        ));
    }
    let from_game: Vec<&str> = paths
        .iter()
        .filter(ours)
        .map(|p| name(p))
        .filter(|n| !n.eq_ignore_ascii_case("F1Manager24.exe"))
        .collect();
    out.push_str(&format!(
        "from the game's Win64 folder: {}\n",
        if from_game.is_empty() {
            "nothing but the exe".to_owned()
        } else {
            from_game.join(", ")
        }
    ));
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

/// The file `watch` writes in the session when the game that started is not the copy the launcher staged into.
pub const COPY_FILE: &str = "copy.log";
pub(super) const GAME_EXE: &str = "F1Manager24.exe";

fn running_exe(evidence: &[String]) -> Option<&str> {
    let path = evidence.iter().find_map(|l| l.strip_prefix("running exe: "))?;
    (!path.starts_with("not read") && !path.starts_with("process not opened")).then_some(path)
}

/// Whether `path` is the game's exe: a pid that was reused by another program names that program's exe instead.
pub fn is_game_exe(path: &str) -> bool {
    name(path).eq_ignore_ascii_case(GAME_EXE)
}

fn folder(path: &str) -> &str {
    path.rsplit_once(['\\', '/']).map_or(path, |(dir, _)| dir)
}

/// The game's own exe the evidence line `running exe:` names, against the folder the launcher staged `version.dll` in:
/// a game started from another copy never loads the staged proxy.
pub fn exe_line(evidence: &[String], win64: &str) -> Option<String> {
    let path = running_exe(evidence)?;
    Some(if under(path, win64) {
        format!("the running exe is in the folder where version.dll was staged: {path}")
    } else {
        format!("the running exe is NOT in the folder where version.dll was staged ({win64}): {path}")
    })
}

/// Every F1Manager24.exe in `running`, with the exe path `exe_of` reads for it: a pid whose image is another program
/// (a reused pid, an overlay) is left out, and one whose path cannot be read is listed with an empty path.
pub fn game_processes(
    running: &[super::play::Running],
    exe_of: &dyn Fn(u32) -> Option<String>,
) -> Vec<(u32, String)> {
    running
        .iter()
        .filter_map(|r| match exe_of(r.pid) {
            Some(path) if is_game_exe(&path) => Some((r.pid, path)),
            Some(_) => None,
            None => Some((r.pid, String::new())),
        })
        .collect()
}

/// The `F1Manager24.exe` processes and the folder each runs from, one line for `modules.log`.
pub fn processes_line(procs: &[(u32, String)]) -> String {
    if procs.is_empty() {
        return "F1Manager24.exe processes: none seen\n".to_owned();
    }
    let each: Vec<String> = procs
        .iter()
        .map(|(pid, path)| {
            if path.is_empty() {
                format!("pid {pid} (exe not read)")
            } else {
                format!("pid {pid} in {}", folder(path))
            }
        })
        .collect();
    format!("F1Manager24.exe processes: {}\n", each.join("; "))
}

/// What the player is told when an F1Manager24.exe runs from another folder than the one the launcher staged into
/// (`win64`); none when every running one is in it, or when none could be read. The stock root exe, in a folder
/// above `win64` (Steam's bootstrap that starts the nested exe), is the same install, not another copy.
pub fn copy_notice(procs: &[(u32, String)], win64: &str) -> Option<String> {
    let elsewhere: Vec<&(u32, String)> = procs
        .iter()
        .filter(|(_, p)| !p.is_empty() && !under(p, win64) && !under(win64, folder(p)))
        .collect();
    let first = elsewhere.first()?;
    let also = procs.iter().any(|(_, p)| under(p, win64));
    Some(format!(
        "The game that started is in {} (pid {}), but Swofty staged into {win64}{}: launch the game from the folder \
         Swofty staged into, or set the game folder in the launcher to the first. Until then the addons' native \
         features do not run in that copy.",
        folder(&first.1),
        first.0,
        if also { " (a copy there also runs)" } else { "" }
    ))
}

/// [`copy_notice`] for a finished or running session, from the file `watch` wrote in it.
pub fn copy_notice_in(session: &Path) -> Option<String> {
    std::fs::read_to_string(session.join(COPY_FILE))
        .ok()
        .map(|t| t.trim().to_owned())
        .filter(|t| !t.is_empty())
}

/// The game process to follow instead of `gone`: another game exe of the launcher's copy that started, the newest.
pub fn replacement(running: &[super::play::Running], gone: u32) -> Option<u32> {
    let mut inner: Vec<&super::play::Running> = running.iter().filter(|r| r.inner && r.pid != gone).collect();
    inner.sort_by_key(|r| r.started);
    inner.last().map(|r| r.pid)
}

fn exe_path(pid: u32) -> Option<String> {
    running_exe(&manager_evidence(pid)).map(str::to_owned)
}

/// Whether the snapshot `text` is of the game: its `running exe:` line, when it has one, names the game's exe.
fn names_the_game(text: &str) -> bool {
    text.lines()
        .find_map(|l| l.strip_prefix("running exe: "))
        .is_none_or(|p| p.starts_with("not read") || p.starts_with("process not opened") || is_game_exe(p))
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
    let copy = session.join(COPY_FILE);
    std::thread::spawn(move || {
        let mut pid = pid;
        let started = std::time::Instant::now();
        let mut kept = String::new();
        let mut last = String::new();
        let mut at = Duration::ZERO;
        let mut next = FIRST;
        loop {
            std::thread::sleep(next.saturating_sub(at));
            at = next;
            let label = format!("{} s after the game started", at.as_secs());
            let mut shot = snapshot(&label, &win64, saved.as_deref(), pid).filter(|t| names_the_game(t));
            if shot.is_none()
                && let Some(next) = replacement(&super::play::running(), pid)
            {
                kept.push_str(&format!(
                    "== {label} ==\nthe followed process (pid {pid}) was gone or is not the game; following pid {next}\n"
                ));
                pid = next;
                shot = snapshot(&label, &win64, saved.as_deref(), pid).filter(|t| names_the_game(t));
            }
            let procs = game_processes(&super::play::running(), &exe_path);
            if let Some(notice) = copy_notice(&procs, &win64.to_string_lossy()) {
                std::fs::write(&copy, notice).ok();
            }
            if let Some(text) = shot.as_mut() {
                text.push_str(&processes_line(&procs));
            }
            match shot {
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

    const STAGED: &str = r"C:\Program Files\Epic Games\F1Manager2024\F1Manager24\Binaries\Win64";
    const OTHER: &str = r"C:\Users\name\Epic Games\F1Manager2024\F1Manager24\Binaries\Win64";

    fn running(pids: &[u32]) -> Vec<super::super::play::Running> {
        pids.iter()
            .map(|&pid| super::super::play::Running {
                pid,
                inner: true,
                started: None,
            })
            .collect()
    }

    #[test]
    fn a_mixed_process_list_names_every_game_exe_and_warns_only_for_another_folder() {
        let exe = |pid: u32| match pid {
            10 => Some(format!(r"{STAGED}\F1Manager24.exe")),
            11 => Some(format!(r"{OTHER}\F1Manager24.exe")),
            12 => Some(r"C:\Epic\Overlay\EOSOverlayRenderer-Win64-Shipping.exe".to_owned()),
            _ => None,
        };
        let procs = game_processes(&running(&[10, 11, 12, 13]), &exe);
        assert_eq!(
            procs.iter().map(|p| p.0).collect::<Vec<_>>(),
            vec![10, 11, 13],
            "the overlay renderer is not a game process"
        );
        let line = processes_line(&procs);
        assert!(
            line.contains("pid 10 in C:\\Program Files")
                && line.contains("pid 11 in C:\\Users")
                && line.contains("pid 13 (exe not read)"),
            "{line}"
        );
        let notice = copy_notice(&procs, STAGED).unwrap();
        assert!(
            notice.contains(&format!("The game that started is in {OTHER} (pid 11)"))
                && notice.contains("(a copy there also runs)"),
            "{notice}"
        );
    }

    #[test]
    fn a_handoff_stub_in_the_staged_folder_alone_or_unread_paths_give_no_warning() {
        let one = vec![(10, format!(r"{STAGED}\F1Manager24.exe"))];
        assert_eq!(copy_notice(&one, STAGED), None);
        assert_eq!(copy_notice(&[(7, String::new())], STAGED), None);
        assert_eq!(copy_notice(&[], STAGED), None);
        assert!(processes_line(&[]).contains("none seen"));
        let child = vec![
            (10, format!(r"{STAGED}\F1Manager24.exe")),
            (11, format!(r"{OTHER}\F1Manager24.exe")),
        ];
        assert!(copy_notice(&child, STAGED).unwrap().contains("pid 11"));
        let only_other = vec![(11, format!(r"{OTHER}\F1Manager24.exe"))];
        assert!(!copy_notice(&only_other, STAGED).unwrap().contains("also runs"));
    }

    #[test]
    fn the_steam_root_exe_above_the_staged_folder_is_the_same_install_not_another_copy() {
        let root = r"C:\Program Files (x86)\Steam\steamapps\common\F1 Manager 2024";
        let nested = format!(r"{root}\F1Manager24\Binaries\Win64");
        let both = vec![
            (9044, format!(r"{root}\F1Manager24.exe")),
            (7924, format!(r"{nested}\F1Manager24.exe")),
        ];
        assert_eq!(copy_notice(&both, &nested), None);
        let root_only = vec![(9044, format!(r"{root}\F1Manager24.exe"))];
        assert_eq!(copy_notice(&root_only, &nested), None);
        let with_other = vec![
            (9044, format!(r"{root}\F1Manager24.exe")),
            (7924, format!(r"{nested}\F1Manager24.exe")),
            (11, format!(r"{OTHER}\F1Manager24.exe")),
        ];
        assert!(copy_notice(&with_other, &nested).unwrap().contains("pid 11"));
    }

    #[test]
    fn a_pid_that_another_program_reused_is_not_the_game() {
        assert!(names_the_game(&format!(
            "== 60 s ==\nrunning exe: {}\n",
            p("f1manager24.EXE")
        )));
        assert!(!names_the_game(
            r"running exe: C:\Epic\EOSOverlayRenderer-Win64-Shipping.exe"
        ));
        assert!(names_the_game("running exe: not read (Windows error 31)"));
        assert!(names_the_game("no evidence line"));
    }

    #[test]
    fn the_newest_other_game_process_replaces_a_gone_one() {
        use super::super::play::Running;
        let at = |s: u64| Some(std::time::UNIX_EPOCH + Duration::from_secs(s));
        let r = |pid, inner, s| Running {
            pid,
            inner,
            started: at(s),
        };
        let list = [r(1, true, 10), r(2, true, 20), r(3, false, 30), r(4, true, 15)];
        assert_eq!(replacement(&list, 1), Some(2));
        assert_eq!(replacement(&list, 2), Some(4));
        assert_eq!(replacement(&[r(1, true, 10)], 1), None);
    }

    #[test]
    fn what_loaded_before_a_system_proxy_and_from_the_game_folder_is_listed() {
        let paths = vec![
            p("F1Manager24.exe"),
            r"C:\Windows\System32\ntdll.dll".to_owned(),
            r"C:\Program Files\Overlay\hook64.dll".to_owned(),
            r"C:\Windows\System32\version.dll".to_owned(),
            p("KeplerAPI.dll"),
            p("tbb.dll"),
        ];
        let text = report(&paths, WIN64, Some(r"C:\Windows"));
        assert!(
            text.contains("loaded before the system version.dll (3 modules, the game's exe first): ntdll.dll, hook64.dll\n"),
            "{text}"
        );
        assert!(
            text.contains("from the game's Win64 folder: KeplerAPI.dll, tbb.dll\n"),
            "{text}"
        );
    }

    #[test]
    fn the_games_own_proxy_lists_nothing_before_it() {
        let paths = vec![p("F1Manager24.exe"), p("version.dll")];
        let text = report(&paths, WIN64, Some(r"C:\Windows"));
        assert!(!text.contains("loaded before"), "{text}");
        assert!(
            text.contains("from the game's Win64 folder: version.dll\n"),
            "{text}"
        );
    }

    #[test]
    fn no_version_dll_is_said_so() {
        let text = report(&[p("F1Manager24.exe")], WIN64, None);
        assert!(text.contains("version.dll: not loaded"), "{text}");
    }
}
