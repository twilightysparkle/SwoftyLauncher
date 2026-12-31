use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::times::{Times, times_of};

/// An archive the archive cache keeps under its key, `<key[..2]>/<key>.erp`, with a record beside it of
/// the size and CRC-32 it was kept with. The archive shares its inode with every file linked to it, so a
/// write through any of those links changes the kept bytes too: it is linked out only while it still has
/// that size and checksum.
pub struct ArchiveEntry {
    path: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Sum {
    len: u64,
    crc: u32,
}

/// The record beside an archive [`ArchiveEntry::stand_in`] put in place of another.
#[derive(Serialize, Deserialize)]
struct StoodIn {
    #[serde(flatten)]
    sum: Sum,
    /// What the kept archive was made by.
    made: String,
    /// The times the archive had when a build last read it through and it had `sum`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    seen: Option<Times>,
}

impl StoodIn {
    fn beside(path: &Path) -> Option<Self> {
        let record = std::fs::read(path.with_extension("sum")).ok()?;
        serde_json::from_slice(&record).ok()
    }
}

/// A file linked to an archive of the cache, which had the size and checksum it was kept with then.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Linked {
    /// Names the archive's bytes: the key it is kept under, which says what it was made from, its size and its checksum.
    pub(crate) bytes: String,
    times: Option<Times>,
    len: u64,
    /// The archive's own number on its volume, which another file in its place never has while the cache keeps it.
    id: Option<(u64, u128)>,
}

impl Linked {
    /// Whether `path`, with the size and times it has now, is still the file that was linked. Its number has to match
    /// too: a file put in its place within one step of the clock can have the same times. One whose number can't be told
    /// counts as another file. A write into the file itself with the same size and times goes unnoticed, but it would
    /// change the archive in the cache too, which nothing may do.
    pub(crate) fn untouched(&self, path: &Path, len: u64, now: Option<Times>) -> bool {
        now.is_some()
            && self.times == now
            && self.len == len
            && self.id.is_some()
            && self.id == crate::platform::disk::file_id(path)
    }
}

impl ArchiveEntry {
    pub fn at(dir: &Path, key: &str) -> Self {
        Self {
            path: dir.join(&key[..2]).join(format!("{key}.erp")),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn record(&self) -> PathBuf {
        self.path.with_extension("sum")
    }

    /// Links `out` to the kept archive and marks it used, when it still has the size and checksum it was
    /// kept with; false when there is none, its bytes changed or it cannot link.
    pub fn link_to(&self, out: &Path) -> bool {
        self.link_summed(out, sum)
    }

    /// [`ArchiveEntry::link_to`], saying what it linked.
    pub(crate) fn link(&self, out: &Path) -> Option<Linked> {
        let mut had = None;
        let linked = self.link_summed(out, |path| {
            had = sum(path);
            had
        });
        let Sum { len, crc } = had.filter(|_| linked)?;
        let key = self.path.file_stem()?.to_str()?;
        Some(Linked {
            bytes: format!("{key}|{len}|{crc}"),
            times: times_of(out),
            len,
            id: crate::platform::disk::file_id(out),
        })
    }

    /// [`ArchiveEntry::link_to`] with the size and checksum the archive has now from `sum`, which a caller that
    /// took them already gives.
    pub(crate) fn link_summed(&self, out: &Path, sum: impl FnOnce(&Path) -> Option<Sum>) -> bool {
        let kept: Option<Sum> = std::fs::read(self.record())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok());
        if !kept.is_some_and(|kept| intact(&self.path, kept, sum))
            || std::fs::hard_link(&self.path, out).is_err()
        {
            return false;
        }
        super::mark_used(&self.path);
        true
    }

    /// Puts a link to the kept archive in place of the one at `path`, which it was made from, with a record beside it
    /// of its size, its checksum and what it was `made` by. False, with the file at `path` as it was, when it can't.
    pub(crate) fn stand_in(&self, path: &Path, made: &str) -> bool {
        let kept = std::fs::read(self.record()).ok();
        let Some(sum) = kept.and_then(|b| serde_json::from_slice(&b).ok()) else {
            return false;
        };
        let stood_in = StoodIn {
            sum,
            made: made.to_owned(),
            seen: None,
        };
        let record = path.with_extension("sum");
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        std::fs::remove_file(&tmp).ok();
        // The record goes first: one that isn't of the file beside it makes a build place the archive again.
        let done = std::fs::hard_link(&self.path, &tmp).is_ok()
            && std::fs::write(&record, serde_json::to_vec(&stood_in).expect("json")).is_ok()
            && std::fs::rename(&tmp, path).is_ok();
        if !done {
            std::fs::remove_file(&tmp).ok();
            std::fs::remove_file(&record).ok();
        }
        done
    }

    /// Keeps `out`, an archive just written, in place of whatever was kept here, with its size and
    /// checksum; false when it cannot.
    pub fn keep(&self, out: &Path) -> bool {
        let Some(s) = sum(out) else {
            return false;
        };
        let record = self.record();
        std::fs::remove_file(&record).ok();
        std::fs::remove_file(&self.path).ok();
        self.path
            .parent()
            .is_some_and(|dir| std::fs::create_dir_all(dir).is_ok())
            && std::fs::hard_link(out, &self.path).is_ok()
            && std::fs::write(&record, serde_json::to_vec(&s).expect("json")).is_ok()
    }
}

/// Whether the file at `path` still has the size and checksum `kept`, going by those it has now from `sum`.
fn intact(path: &Path, kept: Sum, sum: impl FnOnce(&Path) -> Option<Sum>) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.len() == kept.len) && sum(path) == Some(kept)
}

/// Whether the archive at `path` is still the one [`ArchiveEntry::stand_in`] put there, going by the checksum it has now
/// from `sum`, and one `made` the same way. None when nothing was put in its place; a record that can't be read says it
/// isn't.
pub(crate) fn stands_in(path: &Path, made: &str, sum: impl FnOnce(&Path) -> Option<Sum>) -> Option<bool> {
    let record = match std::fs::read(path.with_extension("sum")) {
        Ok(record) => record,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(_) => return Some(false),
    };
    let stood_in: Option<StoodIn> = serde_json::from_slice(&record).ok();
    Some(stood_in.is_some_and(|s| s.made == made && intact(path, s.sum, sum)))
}

/// The size and checksum of the archive at `path`, which [`ArchiveEntry::stand_in`] put there, without reading it: None
/// unless [`mark_seen`] recorded that it had them and no write, link or replacement moved its times since.
pub(crate) fn seen(path: &Path) -> Option<Sum> {
    let stood_in = StoodIn::beside(path)?;
    let unchanged = stood_in.seen.is_some() && stood_in.seen == times_of(path);
    unchanged.then_some(stood_in.sum)
}

/// Records that the archive at `path` had its size and checksum while it had `times`, so [`seen`] knows them until
/// those move. The archive goes to the disk first: after a power loss it could have the same times and other bytes.
pub(crate) fn mark_seen(path: &Path, times: Times) {
    let Some(mut stood_in) = StoodIn::beside(path) else {
        return;
    };
    if crate::sync_file(path).is_ok() && times_of(path) == Some(times) {
        stood_in.seen = Some(times);
        crate::write_json_shared(&path.with_extension("sum"), &stood_in).ok();
    }
}

pub(crate) fn sum(path: &Path) -> Option<Sum> {
    sum_while(path, || true)
}

/// The size and checksum of the file at `path`; None when it can't be read, or once `go_on` says no.
pub(crate) fn sum_while(path: &Path, go_on: impl Fn() -> bool) -> Option<Sum> {
    let mut file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let mut crc = flate2::Crc::new();
    let mut buf = vec![0; 1 << 20];
    let mut read = 0u64;
    loop {
        if !go_on() {
            return None;
        }
        let n = file.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        crc.update(&buf[..n]);
        read += n as u64;
    }
    (read == len).then_some(Sum { len, crc: crc.sum() })
}

/// Changes the byte in the middle of the file at `path` in place, keeping its size and write time.
#[cfg(test)]
pub(crate) fn change_a_byte_in_place(path: &Path) {
    use std::io::{Seek, SeekFrom, Write};
    let meta = std::fs::metadata(path).unwrap();
    let at = meta.len() / 2;
    let byte = std::fs::read(path).unwrap()[at as usize];
    let mut f = std::fs::File::options().write(true).open(path).unwrap();
    f.seek(SeekFrom::Start(at)).unwrap();
    f.write_all(&[byte ^ 0xff]).unwrap();
    f.set_modified(meta.modified().unwrap()).unwrap();
}

/// The archives kept in the archive cache at `dir`.
#[cfg(test)]
pub(crate) fn kept_archives(dir: &Path) -> Vec<PathBuf> {
    let mut kept: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .flat_map(|sub| std::fs::read_dir(sub.path()).into_iter().flatten().flatten())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "erp"))
        .collect();
    kept.sort();
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_file_with_the_times_of_a_linked_one_is_not_taken_for_it() {
        let dir = std::env::temp_dir().join(format!("swofty-archive-linked-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let written = dir.join("written.erp");
        std::fs::write(&written, b"ring").unwrap();
        let entry = ArchiveEntry::at(&dir.join("cache"), "ab12cd");
        assert!(entry.keep(&written));
        let out = dir.join("one.erp");
        let linked = entry.link(&out).unwrap();
        assert!(linked.untouched(&out, 4, linked.times));
        assert!(!linked.untouched(&out, 5, linked.times), "another size");
        assert!(!linked.untouched(&out, 4, None), "times that can't be told");
        std::fs::remove_file(&out).unwrap();
        std::fs::write(&out, b"king").unwrap();
        assert!(
            !linked.untouched(&out, 4, linked.times),
            "within one step of the clock"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_kept_archive_links_out_only_while_it_has_the_size_and_checksum_it_was_kept_with() {
        let dir = std::env::temp_dir().join(format!("swofty-archive-entry-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let bytes: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        let written = dir.join("written.erp");
        std::fs::write(&written, &bytes).unwrap();
        let entry = ArchiveEntry::at(&dir.join("cache"), "ab12cd");
        assert!(entry.keep(&written));
        assert!(entry.link_to(&dir.join("one.erp")));
        assert_eq!(std::fs::read(dir.join("one.erp")).unwrap(), bytes);

        change_a_byte_in_place(entry.path());
        assert_eq!(std::fs::metadata(entry.path()).unwrap().len(), bytes.len() as u64);
        assert_eq!(kept_archives(&dir.join("cache")), [entry.path()]);
        assert!(
            !entry.link_to(&dir.join("two.erp")),
            "a byte changed in place, the size and the write time kept"
        );
        assert!(!dir.join("two.erp").exists());

        std::fs::write(&written, &bytes).unwrap();
        assert!(entry.keep(&written));
        std::fs::File::options()
            .write(true)
            .open(entry.path())
            .unwrap()
            .set_len(1000)
            .unwrap();
        assert!(!entry.link_to(&dir.join("three.erp")), "a cut short archive");

        let fresh = dir.join("fresh.erp");
        std::fs::write(&fresh, &bytes).unwrap();
        assert!(entry.keep(&fresh));
        assert!(
            entry.link_to(&dir.join("four.erp")),
            "kept again from a new write"
        );
        assert_eq!(std::fs::read(dir.join("four.erp")).unwrap(), bytes);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn an_archive_kept_without_its_record_is_never_linked_out() {
        let dir = std::env::temp_dir().join(format!("swofty-archive-entry-bare-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        let entry = ArchiveEntry::at(&dir, "ef34");
        std::fs::create_dir_all(entry.path().parent().unwrap()).unwrap();
        std::fs::write(entry.path(), b"an archive an older build kept").unwrap();
        assert!(!entry.link_to(&dir.join("out.erp")));
        std::fs::remove_dir_all(&dir).ok();
    }
}
