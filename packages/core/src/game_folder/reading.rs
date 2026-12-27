//! Reading addon files for their digests, which takes minutes on a slow disk. Everyone in this process who wants the
//! digests kept in one file reads through the same [`Files`]: one file at a time, and no file twice. A [`ReadWatch`]
//! says how far a reader is, and stops it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use serde_json::Value;
use sha2::{Digest, Sha256};

use super::baseline::{Hashes, Stamp, hex, sha256_bytes, sha256_watched};
use crate::addons::builtin::loader_files;
use crate::manifest::MANIFEST_FILE;
use crate::{Error, Result, read_json};

/// How often a reader that waits for another one's file looks whether it was stopped.
const LOOK: Duration = Duration::from_millis(200);

/// How far a reader is: `done` of the `total` addons with files it didn't know, and `bytes` of their `total_bytes`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Reading {
    pub done: usize,
    pub total: usize,
    pub bytes: u64,
    pub total_bytes: u64,
}

/// Follows a read from another thread, and stops it.
#[derive(Debug, Clone, Default)]
pub struct ReadWatch(Arc<Mutex<Watched>>);

#[derive(Debug, Default)]
struct Watched {
    now: Option<Reading>,
    end: End,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum End {
    #[default]
    Open,
    Stopped,
    Passed,
}

impl ReadWatch {
    /// How far the read is, while it has files to read.
    pub fn now(&self) -> Option<Reading> {
        self.lock().now
    }

    /// Ends the read with [`Error::Cancelled`]. False once it [`ReadWatch::pass`]ed.
    pub fn stop(&self) -> bool {
        let mut w = self.lock();
        if w.end == End::Passed {
            return false;
        }
        w.end = End::Stopped;
        w.now = None;
        true
    }

    pub fn stopped(&self) -> bool {
        self.lock().end == End::Stopped
    }

    /// Goes on past the read: it can't be stopped any more, or it was already, which is the error.
    pub fn pass(&self) -> Result<()> {
        let mut w = self.lock();
        if w.end == End::Stopped {
            return Err(Error::Cancelled);
        }
        w.end = End::Passed;
        Ok(())
    }

    pub(crate) fn check(&self) -> Result<()> {
        match self.stopped() {
            true => Err(Error::Cancelled),
            false => Ok(()),
        }
    }

    fn show(&self, now: Option<Reading>) {
        let mut w = self.lock();
        w.now = now.filter(|_| w.end != End::Stopped);
    }

    fn lock(&self) -> MutexGuard<'_, Watched> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The digests of one file, and the file being read for them with the bytes read of it.
struct Shared {
    state: Mutex<State>,
    freed: Condvar,
}

struct State {
    hashes: Hashes,
    reading: Option<(PathBuf, u64)>,
}

impl Shared {
    /// The digests kept in `path`, with every reader that has them open now.
    fn open(path: PathBuf) -> Arc<Self> {
        static OPEN: Mutex<BTreeMap<PathBuf, Weak<Shared>>> = Mutex::new(BTreeMap::new());
        let mut open = OPEN.lock().unwrap_or_else(PoisonError::into_inner);
        open.retain(|_, shared| shared.strong_count() > 0);
        if let Some(shared) = open.get(&path).and_then(Weak::upgrade) {
            return shared;
        }
        let shared = Arc::new(Self {
            state: Mutex::new(State {
                hashes: Hashes::open(path.clone()),
                reading: None,
            }),
            freed: Condvar::new(),
        });
        open.insert(path, Arc::downgrade(&shared));
        shared
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// This reader's turn to read a file.
struct Turn<'a>(&'a Shared);

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        self.0.lock().reading = None;
        self.0.freed.notify_all();
    }
}

/// A reader of the digests kept in one file.
pub struct Files {
    shared: Arc<Shared>,
    watch: ReadWatch,
    now: Reading,
    /// The files each addon still has to read, with their sizes.
    planned: BTreeMap<String, BTreeMap<PathBuf, u64>>,
    /// The same of the addon being read, while it has any.
    addon: Option<BTreeMap<PathBuf, u64>>,
    /// It read a file since the digests were last written.
    unwritten: bool,
}

impl Files {
    pub fn open(path: PathBuf, watch: &ReadWatch) -> Self {
        Self {
            shared: Shared::open(path),
            watch: watch.clone(),
            now: Reading::default(),
            planned: BTreeMap::new(),
            addon: None,
            unwritten: false,
        }
    }

    /// Counts the files of the addon `id` in `dir` whose digests aren't known in what there is to read.
    pub fn plan(&mut self, id: &str, dir: &Path) {
        let files = loader_files(dir).unwrap_or_default();
        let shared = self.shared.lock();
        let unknown: BTreeMap<PathBuf, u64> = files
            .into_values()
            .filter(|path| shared.hashes.known(path).is_none())
            .filter_map(|path| std::fs::metadata(&path).ok().map(|m| (path, m.len())))
            .filter(|(_, len)| *len > 0)
            .collect();
        drop(shared);
        if unknown.is_empty() {
            return;
        }
        self.now.total += 1;
        self.now.total_bytes += unknown.values().sum::<u64>();
        self.planned.insert(id.to_owned(), unknown);
    }

    /// Starts on the addon `id`.
    pub fn start(&mut self, id: &str) -> Result<()> {
        self.watch.check()?;
        self.addon = self.planned.remove(id);
        self.show(0);
        Ok(())
    }

    /// The addon is read: writes the digests, so a launcher that closes now has them the next time.
    pub fn end(&mut self) {
        if let Some(rest) = self.addon.take() {
            self.now.done += 1;
            self.now.bytes += rest.values().sum::<u64>();
            self.show(0);
        }
        self.write();
    }

    /// Everything is read. A read that was stopped is an error even when nothing noticed.
    pub fn finish(mut self) -> Result<()> {
        self.watch.check()?;
        self.unwritten = false;
        self.shared.lock().hashes.save();
        Ok(())
    }

    /// The SHA-256 of `path`, read only when its metadata changed since the last time.
    pub fn sha256(&mut self, path: &Path) -> Result<String> {
        let shared = self.shared.clone();
        let mut state = shared.lock();
        loop {
            self.watch.check()?;
            if let Some(sha) = state.hashes.known(path) {
                drop(state);
                self.count(path);
                return Ok(sha);
            }
            match &state.reading {
                None => break,
                Some((at, bytes)) if at == path => self.show_part(path, *bytes),
                Some(_) => {}
            }
            state = shared
                .freed
                .wait_timeout(state, LOOK)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        state.reading = Some((path.to_path_buf(), 0));
        drop(state);
        let turn = Turn(&shared);
        let before = Stamp::of(path);
        let sha = sha256_watched(path, &mut |bytes| {
            self.watch.check()?;
            if let Some(reading) = &mut shared.lock().reading {
                reading.1 = bytes;
            }
            self.show_part(path, bytes);
            Ok(())
        })?;
        shared.lock().hashes.took(path, before, &sha);
        drop(turn);
        self.unwritten = true;
        self.count(path);
        Ok(sha)
    }

    fn count(&mut self, path: &Path) {
        if let Some(len) = self.addon.as_mut().and_then(|a| a.remove(path)) {
            self.now.bytes += len;
            self.show(0);
        }
    }

    fn show_part(&self, path: &Path, bytes: u64) {
        if let Some(len) = self.addon.as_ref().and_then(|a| a.get(path)) {
            self.show(bytes.min(*len));
        }
    }

    fn show(&self, part: u64) {
        let now = Reading {
            bytes: self.now.bytes + part,
            ..self.now
        };
        self.watch.show((now.total > 0).then_some(now));
    }

    fn write(&mut self) {
        if std::mem::take(&mut self.unwritten) {
            self.shared.lock().hashes.write();
        }
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        self.write();
        self.watch.show(None);
    }
}

/// What the addon folder `dir` holds, as a SHA-256 over its files' paths and bytes. The manifest counts without its
/// `origin`, which names the player's own download, and files that change nothing in game don't count.
pub fn folder_sum(dir: &Path, files: &mut Files) -> Result<String> {
    let mut h = Sha256::new();
    for (rel, path) in loader_files(dir)? {
        if leaves_no_trace(&rel) {
            continue;
        }
        let manifest = (rel == MANIFEST_FILE)
            .then(|| read_json::<Value>(&path).ok())
            .flatten();
        let sha = match manifest {
            Some(mut doc) => {
                if let Some(o) = doc.as_object_mut() {
                    o.remove("origin");
                }
                sha256_bytes(&serde_json::to_vec(&sorted(doc)).expect("serialisable"))
            }
            None => files.sha256(&path)?,
        };
        h.update(format!("{rel}\0{sha}\n"));
    }
    Ok(hex(&h.finalize()))
}

/// Whether the file `rel` of an addon's folder changes nothing in game.
fn leaves_no_trace(rel: &str) -> bool {
    let hidden = |part: &str| part.starts_with('.') || part == "__MACOSX" || part == "logs";
    let noted = |ext: &str| {
        ["log", "md", "tmp", "txt"]
            .iter()
            .any(|k| ext.eq_ignore_ascii_case(k))
    };
    rel.split('/').any(hidden) || rel.rsplit_once('.').is_some_and(|(_, ext)| noted(ext))
}

/// `v` with every object's keys in order.
pub(crate) fn sorted(v: Value) -> Value {
    match v {
        Value::Object(map) => {
            let mut entries: Vec<(String, Value)> = map.into_iter().collect();
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            Value::Object(entries.into_iter().map(|(k, v)| (k, sorted(v))).collect())
        }
        Value::Array(items) => Value::Array(items.into_iter().map(sorted).collect()),
        v => v,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEPT: &str = "hashes.json";

    fn folder(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let root = std::env::temp_dir().join(format!("swofty-reading-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        for (rel, text) in files {
            let path = root.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        root
    }

    fn known(root: &Path, rel: &str) -> bool {
        Hashes::open(root.join(KEPT)).known(&root.join(rel)).is_some()
    }

    #[test]
    fn a_read_says_how_far_it_is_and_is_kept_addon_by_addon() {
        let root = folder("far", &[("a/1", "one"), ("a/2", "four"), ("b/1", "seven")]);
        let watch = ReadWatch::default();
        let mut files = Files::open(root.join(KEPT), &watch);
        files.plan("a", &root.join("a"));
        files.plan("b", &root.join("b"));
        let at = |done, bytes| {
            Some(Reading {
                done,
                total: 2,
                bytes,
                total_bytes: 12,
            })
        };
        files.start("a").unwrap();
        assert_eq!(watch.now(), at(0, 0));
        assert_eq!(files.sha256(&root.join("a/1")).unwrap(), sha256_bytes(b"one"));
        assert_eq!(watch.now(), at(0, 3));
        assert!(!known(&root, "a/1"));
        files.end();
        assert_eq!(
            watch.now(),
            at(1, 7),
            "a file the addon didn't need counts as read"
        );
        assert!(known(&root, "a/1") && !known(&root, "a/2"));
        files.start("b").unwrap();
        files.sha256(&root.join("b/1")).unwrap();
        files.end();
        files.finish().unwrap();
        assert_eq!(watch.now(), None);
        assert!(known(&root, "b/1"));

        let mut again = Files::open(root.join(KEPT), &watch);
        again.plan("b", &root.join("b"));
        again.start("b").unwrap();
        assert_eq!(watch.now(), None, "nothing to read");
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_reader_waits_for_the_file_another_one_reads_and_takes_its_digest() {
        let root = folder("shared", &[("a", "one")]);
        let path = root.join("a");
        let shared = Shared::open(root.join(KEPT));
        shared.lock().reading = Some((path.clone(), 0));
        let reader = {
            let (at, path) = (root.join(KEPT), path.clone());
            std::thread::spawn(move || Files::open(at, &ReadWatch::default()).sha256(&path))
        };
        let turn = Turn(&shared);
        shared
            .lock()
            .hashes
            .took(&path, Stamp::of(&path), "the other one's");
        drop(turn);
        assert_eq!(reader.join().unwrap().unwrap(), "the other one's");
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_stopped_read_ends_even_while_it_waits_and_leaves_the_others_reading() {
        let root = folder("stop", &[("a", "one"), ("b", "two")]);
        let path = root.join("a");
        let shared = Shared::open(root.join(KEPT));
        shared.lock().reading = Some((path.clone(), 0));
        let watch = ReadWatch::default();
        let reader = {
            let (at, path, watch) = (root.join(KEPT), path.clone(), watch.clone());
            std::thread::spawn(move || Files::open(at, &watch).sha256(&path))
        };
        assert!(watch.stop());
        assert!(matches!(reader.join().unwrap(), Err(Error::Cancelled)));
        drop(Turn(&shared));

        let mut stopped = Files::open(root.join(KEPT), &watch);
        assert!(matches!(stopped.start("a"), Err(Error::Cancelled)));
        assert!(matches!(stopped.finish(), Err(Error::Cancelled)));
        let mut other = Files::open(root.join(KEPT), &ReadWatch::default());
        assert_eq!(other.sha256(&path).unwrap(), sha256_bytes(b"one"));
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_read_that_passed_cant_be_stopped_and_a_stopped_one_doesnt_pass() {
        let passed = ReadWatch::default();
        passed.pass().unwrap();
        assert!(!passed.stop() && !passed.stopped());
        let stopped = ReadWatch::default();
        assert!(stopped.stop());
        assert!(matches!(stopped.pass(), Err(Error::Cancelled)));
    }

    #[test]
    fn a_folders_sum_stays_what_players_already_compare() {
        let root = folder(
            "sum",
            &[
                (
                    "a/swofty.json",
                    r#"{"version":"1.0.0","origin":{"file":"x.zip"},"id":"t.a"}"#,
                ),
                ("a/db/ops.json", "1"),
                ("a/README.md", "notes"),
                ("a/logs/run.json", "1"),
            ],
        );
        let mut files = Files::open(root.join(KEPT), &ReadWatch::default());
        assert_eq!(
            folder_sum(&root.join("a"), &mut files).unwrap(),
            "587fe0eb42eb77eac68e1312dccebd9ec9ea8edb203f87cd60e7db92d37e0e8b"
        );
        std::fs::remove_dir_all(&root).ok();
    }
}
