//! The pack cache under `<data>/cache/render/`: at most 3 packs over every add-on, oldest by mtime deleted first,
//! never one whose job file still exists and was requested in the last 30 minutes. At start, packs older than 7
//! days go, and so do unfinished packs and state files whose job file is gone.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::Paths;
use crate::job::{valid_addon, valid_id};

pub const KEEP: usize = 3;
pub const RECENT: Duration = Duration::from_secs(30 * 60);
pub const MAX_AGE: Duration = Duration::from_secs(7 * 24 * 3600);

struct Entry {
    addon: String,
    id: String,
    path: PathBuf,
    modified: SystemTime,
}

/// The files in `dir/<addon>/` named `<job><suffix>`.
fn files(dir: &Path, suffix: &str) -> Vec<Entry> {
    let mut out = Vec::new();
    let Ok(addons) = std::fs::read_dir(dir) else {
        return out;
    };
    for addon in addons.flatten() {
        let Some(name) = addon.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if !valid_addon(&name) || !addon.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let Ok(found) = std::fs::read_dir(addon.path()) else {
            continue;
        };
        for file in found.flatten() {
            let Some(id) = file
                .file_name()
                .to_str()
                .and_then(|f| f.strip_suffix(suffix))
                .map(str::to_owned)
            else {
                continue;
            };
            let Ok(meta) = std::fs::symlink_metadata(file.path()) else {
                continue;
            };
            if !valid_id(&id) || !meta.is_file() {
                continue;
            }
            out.push(Entry {
                addon: name.clone(),
                id,
                path: file.path(),
                modified: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            });
        }
    }
    out
}

fn job_requested(paths: &Paths, addon: &str, id: &str) -> Option<SystemTime> {
    std::fs::metadata(paths.job_file(addon, id))
        .ok()
        .map(|m| m.modified().unwrap_or(SystemTime::UNIX_EPOCH))
}

fn delete(path: &Path, why: &str, log: &mut Vec<String>) {
    if std::fs::remove_file(path).is_ok() {
        log.push(format!("cache: deleted {} ({why})", path.display()));
    }
}

/// The start-up clean: packs older than 7 days, then unfinished packs and state files whose job is gone, then
/// [`enforce`]. Returns a log line per file deleted.
pub fn clean_at_start(paths: &Paths, now: SystemTime) -> Vec<String> {
    let mut log = Vec::new();
    for pack in files(&paths.cache(), ".swseq") {
        if now.duration_since(pack.modified).is_ok_and(|age| age > MAX_AGE) {
            delete(&pack.path, "older than 7 days", &mut log);
        }
    }
    for part in files(&paths.cache(), ".swseq.part") {
        if job_requested(paths, &part.addon, &part.id).is_none() {
            delete(&part.path, "its job is gone", &mut log);
        }
    }
    for state in files(&paths.jobs(), ".state") {
        if job_requested(paths, &state.addon, &state.id).is_none() {
            delete(&state.path, "its job is gone", &mut log);
        }
    }
    for part in files(&paths.jobs(), ".state.part") {
        delete(&part.path, "left over", &mut log);
    }
    log.extend(enforce(paths, now));
    log
}

/// Deletes the oldest packs until at most [`KEEP`] are left, skipping any whose job file exists and was
/// requested in the last 30 minutes. Returns a log line per pack deleted.
pub fn enforce(paths: &Paths, now: SystemTime) -> Vec<String> {
    let mut log = Vec::new();
    let mut packs = files(&paths.cache(), ".swseq");
    if packs.len() <= KEEP {
        return log;
    }
    packs.sort_by(|a, b| (a.modified, &a.path).cmp(&(b.modified, &b.path)));
    let mut left = packs.len();
    for pack in &packs {
        if left <= KEEP {
            break;
        }
        let recent =
            job_requested(paths, &pack.addon, &pack.id).is_some_and(|at| match now.duration_since(at) {
                Ok(age) => age < RECENT,
                Err(_) => true,
            });
        if recent {
            continue;
        }
        let before = log.len();
        delete(&pack.path, "more than 3 packs", &mut log);
        if log.len() > before {
            left -= 1;
        }
    }
    log
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    const A: &str = "swofty.f1-broadcast-overlay";
    const B: &str = "someone.other";

    fn id(n: u8) -> String {
        format!("{:0>32}", n)
    }

    fn touch(path: &Path, at: SystemTime) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"x").unwrap();
        std::fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(at)
            .unwrap();
    }

    fn ago(now: SystemTime, minutes: u64) -> SystemTime {
        now - Duration::from_secs(minutes * 60)
    }

    #[test]
    fn at_most_three_packs_stay_oldest_first() {
        let dir = TempDir::new("cache-keep");
        let paths = Paths::new(dir.path());
        let now = SystemTime::now();
        for n in 1..=5u8 {
            touch(
                &paths.pack(if n % 2 == 0 { A } else { B }, &id(n)),
                ago(now, 100 - u64::from(n)),
            );
        }
        let log = enforce(&paths, now);
        assert_eq!(log.len(), 2, "{log:?}");
        assert!(!paths.pack(B, &id(1)).exists());
        assert!(!paths.pack(A, &id(2)).exists());
        for n in 3..=5u8 {
            assert!(paths.pack(if n % 2 == 0 { A } else { B }, &id(n)).exists());
        }
        assert!(enforce(&paths, now).is_empty());
    }

    #[test]
    fn a_pack_requested_in_the_last_30_minutes_is_kept() {
        let dir = TempDir::new("cache-recent");
        let paths = Paths::new(dir.path());
        let now = SystemTime::now();
        for n in 1..=5u8 {
            touch(&paths.pack(A, &id(n)), ago(now, 100 - u64::from(n)));
        }
        // The two oldest packs: one requested 10 minutes ago, one whose job was requested 40 minutes ago.
        touch(&paths.job_file(A, &id(1)), ago(now, 10));
        touch(&paths.job_file(A, &id(2)), ago(now, 40));
        enforce(&paths, now);
        assert!(paths.pack(A, &id(1)).exists(), "requested 10 minutes ago");
        assert!(!paths.pack(A, &id(2)).exists(), "requested 40 minutes ago");
        assert!(!paths.pack(A, &id(3)).exists());
        assert!(paths.pack(A, &id(4)).exists());
        assert!(paths.pack(A, &id(5)).exists());
    }

    #[test]
    fn every_pack_recent_keeps_more_than_three() {
        let dir = TempDir::new("cache-all-recent");
        let paths = Paths::new(dir.path());
        let now = SystemTime::now();
        for n in 1..=4u8 {
            touch(&paths.pack(A, &id(n)), ago(now, 5));
            touch(&paths.job_file(A, &id(n)), ago(now, 1));
        }
        assert!(enforce(&paths, now).is_empty());
    }

    #[test]
    fn the_start_clean_drops_old_packs_orphans_and_stale_states() {
        let dir = TempDir::new("cache-start");
        let paths = Paths::new(dir.path());
        let now = SystemTime::now();
        touch(&paths.pack(A, &id(1)), ago(now, 8 * 24 * 60));
        touch(&paths.pack(A, &id(2)), ago(now, 6 * 24 * 60));
        let orphan = crate::pack::part_path(&paths.pack(A, &id(3)));
        touch(&orphan, now);
        let kept_part = crate::pack::part_path(&paths.pack(A, &id(4)));
        touch(&kept_part, now);
        touch(&paths.job_file(A, &id(4)), now);
        touch(&paths.state_file(A, &id(4)), now);
        touch(&paths.state_file(A, &id(5)), now);
        let mut left_over = paths.state_file(A, &id(4)).into_os_string();
        left_over.push(".part");
        touch(Path::new(&left_over), now);
        let other = paths.cache().join(A).join("notes.txt");
        touch(&other, ago(now, 30 * 24 * 60));
        let log = clean_at_start(&paths, now);
        assert_eq!(log.len(), 4, "{log:?}");
        assert!(!paths.pack(A, &id(1)).exists());
        assert!(paths.pack(A, &id(2)).exists());
        assert!(!orphan.exists());
        assert!(kept_part.exists());
        assert!(paths.state_file(A, &id(4)).exists());
        assert!(!paths.state_file(A, &id(5)).exists());
        assert!(!Path::new(&left_over).exists());
        assert!(other.exists(), "only the service's own files are touched");
    }
}
