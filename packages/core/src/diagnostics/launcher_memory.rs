//! The memory of the launcher's own processes, resident and swapped, for a log line while the game runs. On
//! Linux the game runs under Proton and cannot see them; on Windows the game logs their private commit itself.

#[cfg(any(target_os = "linux", test))]
use std::collections::BTreeMap;
use std::path::Path;

#[cfg(any(target_os = "linux", test))]
struct Proc {
    parent: u32,
    args: Vec<String>,
}

/// The add-on whose folder under `addons` the file at `program` is in.
#[cfg(any(target_os = "linux", test))]
fn addon_of<'a>(program: &'a str, addons: &Path) -> Option<&'a str> {
    let inside = Path::new(program).strip_prefix(addons).ok()?;
    let mut parts = inside.components();
    let id = parts.next()?.as_os_str().to_str()?;
    parts.next().map(|_| id)
}

#[cfg(any(target_os = "linux", test))]
fn exe(args: &[String]) -> &str {
    let name = args.first().and_then(|a| Path::new(a).file_name()?.to_str());
    name.unwrap_or_default()
        .trim_start_matches('.')
        .trim_end_matches("-wrapped")
}

#[cfg(any(target_os = "linux", test))]
fn interpreter(name: &str) -> bool {
    matches!(name, "sh" | "bash" | "dash" | "node" | "mono" | "wine" | "wine64") || name.starts_with("python")
}

/// What one process is: an add-on's helper program by the add-on's id, whether it is the running program or
/// the script an interpreter runs, the launcher, its command line, its ads helper or that helper's web views.
#[cfg(any(target_os = "linux", test))]
fn label(of: &Proc, all: &BTreeMap<u32, Proc>, addons: &Path) -> Option<String> {
    let name = exe(&of.args);
    let program = match interpreter(name) {
        true => of.args.get(1),
        false => of.args.first(),
    };
    if let Some(id) = program.and_then(|p| addon_of(p, addons)) {
        return Some(format!("helper {id}"));
    }
    match name {
        "swofty-launcher" => Some("launcher".to_owned()),
        "swofty" => Some("cli".to_owned()),
        "swofty-ads" => Some("ads helper".to_owned()),
        _ if name.starts_with("WebKit") => std::iter::successors(all.get(&of.parent), |p| all.get(&p.parent))
            .take(16)
            .any(|p| matches!(exe(&p.args), "swofty-ads" | "swofty-launcher"))
            .then(|| "web views".to_owned()),
        _ => None,
    }
}

#[cfg(any(target_os = "linux", test))]
fn text(groups: &BTreeMap<String, (u64, u32)>) -> Option<String> {
    let mut all: Vec<_> = groups.iter().collect();
    all.sort_by_key(|(_, (kb, _))| std::cmp::Reverse(*kb));
    let total: u64 = all.iter().map(|(_, (kb, _))| kb).sum();
    let named: Vec<String> = all
        .iter()
        .map(|(name, (kb, count))| match count {
            1 => format!("{name} {}", kb >> 10),
            _ => format!("{name} {} in {count}", kb >> 10),
        })
        .collect();
    (!named.is_empty()).then(|| {
        format!(
            "launcher processes, MiB resident and swapped: {} in all; {}",
            total >> 10,
            named.join(", ")
        )
    })
}

/// The anonymous memory a process's `/proc/<pid>/status` gives, in KiB: resident, then swapped.
#[cfg(target_os = "linux")]
pub(super) fn anonymous_kib(status: &str) -> (u64, u64) {
    let kib = |key: &str| {
        status
            .lines()
            .find_map(|l| l.strip_prefix(key))
            .and_then(|v| v.split_whitespace().next()?.parse::<u64>().ok())
            .unwrap_or(0)
    };
    (kib("RssAnon:"), kib("VmSwap:"))
}

/// The line, or nothing where the processes can't be read.
#[cfg(target_os = "linux")]
pub fn line(addons: &Path) -> Option<String> {
    let mut all = BTreeMap::new();
    for entry in std::fs::read_dir("/proc").ok()?.flatten() {
        let Some(pid) = entry.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) else {
            continue;
        };
        let (Ok(cmdline), Ok(stat)) = (
            std::fs::read(entry.path().join("cmdline")),
            std::fs::read_to_string(entry.path().join("stat")),
        ) else {
            continue;
        };
        let args = cmdline
            .split(|&b| b == 0)
            .take(2)
            .map(|a| String::from_utf8_lossy(a).into_owned())
            .collect();
        let parent = stat
            .rsplit_once(')')
            .and_then(|(_, rest)| rest.split_whitespace().nth(1)?.parse().ok())
            .unwrap_or(0);
        all.insert(pid, Proc { parent, args });
    }
    let mut groups = BTreeMap::new();
    for (pid, p) in &all {
        let Some(name) = label(p, &all, addons) else {
            continue;
        };
        let Ok(status) = std::fs::read_to_string(format!("/proc/{pid}/status")) else {
            continue;
        };
        let (ram, swap) = anonymous_kib(&status);
        let resident = ram + swap;
        if resident == 0 {
            continue;
        }
        let group: &mut (u64, u32) = groups.entry(name).or_default();
        group.0 += resident;
        group.1 += 1;
    }
    text(&groups)
}

#[cfg(not(target_os = "linux"))]
pub fn line(_: &Path) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn process(pid: u32, parent: u32, args: &[&str]) -> (u32, Proc) {
        let args = args.iter().map(|a| (*a).to_owned()).collect();
        (pid, Proc { parent, args })
    }

    #[test]
    fn a_helper_is_the_running_program_or_an_interpreters_script() {
        let addons = Path::new("/data/addons");
        let label = |args: &[&str]| label(&process(9, 0, args).1, &BTreeMap::new(), addons);
        let helper = Some("helper t.helper".to_owned());
        assert_eq!(label(&["/data/addons/t.helper/bin/helper"]), helper);
        assert_eq!(label(&["/bin/sh", "/data/addons/t.helper/helper.sh"]), helper);
        assert_eq!(label(&["python3", "/data/addons/t.helper/helper.py"]), helper);
        assert_eq!(label(&["/usr/bin/nvim", "/data/addons/t.helper/helper.py"]), None);
        assert_eq!(label(&["/usr/bin/swofty"]), Some("cli".to_owned()));
        assert_eq!(
            label(&["/usr/bin/.swofty-launcher-wrapped"]),
            Some("launcher".to_owned())
        );
        assert_eq!(label(&["/opt/swofty-ads"]), Some("ads helper".to_owned()));
        assert_eq!(label(&["/usr/bin/bash"]), None);
        assert_eq!(label(&[]), None);
    }

    #[test]
    fn web_views_count_only_under_the_launchers_processes() {
        let all = BTreeMap::from([
            process(1, 0, &["/opt/swofty-ads"]),
            process(2, 1, &["/usr/bin/bwrap"]),
            process(3, 2, &["/usr/lib/webkit/WebKitWebProcess"]),
            process(4, 0, &["/usr/bin/epiphany"]),
            process(5, 4, &["/usr/lib/webkit/WebKitWebProcess"]),
        ]);
        let label = |pid: u32| label(&all[&pid], &all, Path::new("/data/addons"));
        assert_eq!(label(3), Some("web views".to_owned()));
        assert_eq!(label(5), None);
    }

    #[test]
    fn the_line_names_the_largest_first() {
        let groups = BTreeMap::from([
            ("cli".to_owned(), (30 << 10, 1)),
            ("helper t.helper".to_owned(), (300 << 10, 2)),
        ]);
        assert_eq!(
            text(&groups).as_deref(),
            Some(
                "launcher processes, MiB resident and swapped: 330 in all; helper t.helper 300 in 2, cli 30"
            )
        );
        assert_eq!(text(&BTreeMap::new()), None);
    }
}
