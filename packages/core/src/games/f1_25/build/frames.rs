use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::{Sender, SyncSender, channel, sync_channel};
use std::sync::{Condvar, Mutex};
use std::time::Instant;

use sha2::{Digest, Sha256};
use swofty_formats::erp::{ErpFile, REFIT_BATCH, refit_stamp};

use super::ahead::Ahead;
use super::buildhash::{digest_max, hook_written, small_file_digest};
use super::digests;
use super::files::{cached_edit_linked, identity};
use super::tracks::Tracks;
use super::{Built, Pipeline};
use crate::cache::archive_entry::{self, ArchiveEntry, Linked};
use crate::game_folder::baseline::hex;
use crate::parallel::{LOOKING, over_files};
use crate::{Error, Result, io_err};

/// `0` leaves the archives' zstd frames as the addons ship them.
const OFF_ENV: &str = "SWOFTY_FRAME_FIT";
/// How many frames of one archive that stay as they are the build names.
const NAMED: usize = 5;
/// How many archives are looked at or refitted at once. Kept low for hard disks, which read a few files side
/// by side well and lose more to seeking the more there are.
const AT_ONCE: usize = 3;
/// [`AT_ONCE`] where every drive reads from many places at no cost.
const AT_ONCE_SEEKLESS: usize = 6;
/// The archive bytes in flight. A refit holds at most one [`REFIT_BATCH`] of its archive, so an archive counts its
/// length up to that; two large ones never run together, on a small PC's memory or its disk.
const IN_FLIGHT: u64 = 96 << 20;

pub(crate) fn off() -> bool {
    std::env::var(OFF_ENV).is_ok_and(|v| v.trim() == "0")
}

/// Where a game file comes from: the addon's id for the log, and the name the progress line gives it.
pub(super) struct Owner {
    pub addon: String,
    pub shown: String,
}

impl Pipeline<'_, '_> {
    /// Packs the zstd frames again that make the game's decoder set aside more than its own archives do, in every
    /// archive the plan places. The game reads many at once from one fixed heap, and a track full of 8 MiB
    /// frames runs it out while the session loads. The addon's own file stays as it is. `ahead` has the checksums of
    /// the last build's refits, and the next build gets the list of this one's. False when the refit in a placed
    /// track's folder changed or an older launcher made it another way: the folder is gone, and the build starts again to place the track.
    pub(super) fn fit_frames(&mut self, tracks: &Tracks, ahead: &Ahead) -> Result<bool> {
        let run = self.run;
        let cache = run.store.root.join("cache");
        let dirs: Vec<(PathBuf, &str)> = run
            .order
            .iter()
            .map(|id| (run.store.addon_dir(id), id.as_str()))
            .collect();
        let owner = |rel: &str, src: &Path| {
            let track = tracks
                .kept
                .iter()
                .find(|(_, pkg, _)| in_track(rel, &pkg.track_code));
            let from = dirs
                .iter()
                .find(|(dir, _)| src.starts_with(dir))
                .map(|(_, id)| (*id).to_owned());
            let addon = from.or_else(|| track.map(|(_, _, origin)| origin.addon.clone()))?;
            let shown = match track {
                Some((_, pkg, _)) => pkg.track_name.clone().unwrap_or_else(|| pkg.track_code.clone()),
                None => addon.clone(),
            };
            Some(Owner { addon, shown })
        };
        ahead.enough();
        let placed = fit_frames_ahead(&mut self.built, &cache, !off(), None, ahead, &owner, &|| {
            run.cancel()
        })?;
        let list = super::inputs::refits_path(run.store, run.profile);
        crate::write_json_shared(&list, &placed.refits).ok();
        for dir in &placed.damaged {
            crate::activation::place::remove_placed(dir).map_err(io_err(dir))?;
        }
        Ok(placed.damaged.is_empty())
    }
}

/// Whether the game file `rel` belongs to the track `code`, which names the file or a folder it is in.
pub(super) fn in_track(rel: &str, code: &str) -> bool {
    rel.split('/').any(|part| {
        let name = part.split_once('.').map_or(part, |(name, _)| name);
        name.eq_ignore_ascii_case(code)
    })
}

/// The archive cache key of the refit of the archive `name`, whose contents `id` names. A launcher update
/// keeps it unless the refit changed.
pub(super) fn frames_key(id: &str, name: &str) -> String {
    hex(&Sha256::digest(format!("frames {}|{id}|{name}", refit_stamp())))
}

/// The record beside the archive the cache in `archives` keeps under `key`.
fn record(archives: &Path, key: &str) -> PathBuf {
    ArchiveEntry::at(archives, key).path().with_extension("json")
}

/// Marks the entry under `key`, when there is one, as a refit of frames.
fn mark(archives: &Path, key: &str) {
    if record(archives, key).is_file() {
        crate::cache::mark_frames(ArchiveEntry::at(archives, key).path());
    }
}

/// What the cache takes as the contents of an archive.
enum Contents {
    Known(String),
    /// No frame to pack, as an earlier build kept (`earlier`) or this one saw.
    Nothing {
        earlier: bool,
    },
}

/// The [`Contents`] of `src`. A file of an addon is known as the build hash knows it: a small one by its data,
/// a larger one by its path, size and write time. A file in the cache is known by its data, since builds write
/// theirs anew each time, and one with nothing to pack also by its size and write time, which a link keeps, so
/// a later build does not open it. The digest of one that stays where it is, as a track's placed archive does, is
/// kept by its path, size, write time and change time, which moves with every write, so a later build does not read
/// it again. An archive this build `linked` from the archive cache changed its change time just then, so its digest is
/// kept by what names its bytes there. A file a build hook wrote is known by its data up to the build hash's limit
/// for one, and above it as the other files of the folder it is in. `read` counts the bytes of the files read
/// in full.
fn contents(
    src: &Path,
    linked: Option<&Linked>,
    cache: &Path,
    archives: &Path,
    name: &str,
    read: &mut u64,
) -> Result<Contents> {
    let unreadable = || Error::Other(format!("{} can't be read", src.display()));
    let meta = std::fs::metadata(src).map_err(io_err(src))?;
    let hook = cache.parent().is_some_and(|root| hook_written(root, src));
    if !src.starts_with(cache) || (hook && meta.len() <= digest_max(hook)) {
        return match small_file_digest(src, &meta, hook)? {
            Some(digest) => {
                *read += meta.len();
                Ok(Contents::Known(format!("sha256 {digest}")))
            }
            None => identity(src).ok_or_else(unreadable).map(Contents::Known),
        };
    }
    if let Some(why) = crate::durable::damaged(src) {
        return Err(Error::Other(format!("{} is damaged: {why}", src.display())));
    }
    let written = meta.modified().map_err(io_err(src))?;
    let key = frames_key(&format!("nothing|{}|{written:?}", meta.len()), name);
    let nothing = record(archives, &key);
    if nothing.is_file() {
        crate::cache::mark_used(ArchiveEntry::at(archives, &key).path());
        mark(archives, &key);
        return Ok(Contents::Nothing { earlier: true });
    }
    let times = digests::times(src, &meta);
    let linked = linked.filter(|l| l.untouched(src, meta.len(), times));
    let by_link = linked.map(|l| frames_key(&format!("linked|{}", l.bytes), name));
    let by_times = || {
        let (t, path) = times.zip(src.to_str())?;
        let path = digests::key(path, cfg!(windows));
        let id = format!("read|{path}|{}|{}|{}", meta.len(), t.modified, t.changed);
        Some(frames_key(&id, name))
    };
    let seen = by_link.or_else(by_times);
    if let Some(key) = &seen
        && let Ok(digest) = std::fs::read_to_string(record(archives, key))
        && digest.len() == 64
        && digest.bytes().all(|b| b.is_ascii_hexdigit())
    {
        crate::cache::mark_used(ArchiveEntry::at(archives, key).path());
        mark(archives, key);
        return Ok(Contents::Known(digest));
    }
    if !ErpFile::open(src)?.needs_refit()? {
        let dir = nothing.parent().expect("has parent");
        if std::fs::create_dir_all(dir).is_ok() {
            std::fs::write(&nothing, b"[0,[]]").ok();
            mark(archives, &key);
        }
        return Ok(Contents::Nothing { earlier: false });
    }
    let mut file = std::fs::File::open(src).map_err(io_err(src))?;
    let mut digest = Sha256::new();
    let mut buf = vec![0; 1 << 20];
    loop {
        match file.read(&mut buf).map_err(io_err(src))? {
            0 => break,
            n => digest.update(&buf[..n]),
        }
    }
    *read += meta.len();
    let digest = hex(&digest.finalize());
    if let (Some(key), Some(t)) = (seen, times)
        && (linked.is_some() || digests::settled(&t, digests::SETTLED))
        && digests::times_of(src) == Some(t)
    {
        let seen = record(archives, &key);
        if std::fs::create_dir_all(seen.parent().expect("has parent")).is_ok() {
            std::fs::write(&seen, &digest).ok();
            mark(archives, &key);
        }
    }
    Ok(Contents::Known(digest))
}

/// The folder of the placed track the archive `src` is of.
fn placement<'a>(src: &'a Path, cache: &Path) -> Option<&'a Path> {
    let maps = cache.join(crate::cache::MAPS_DIR);
    src.ancestors()
        .find(|dir| dir.parent().and_then(Path::parent) == Some(maps.as_path()))
}

/// The refits a build placed.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Refits {
    /// Where the cache has them, from its folder.
    pub refits: Vec<PathBuf>,
    /// The folders of the placed tracks with a refit that changed since it was put there, or that was made another way
    /// than this launcher makes them.
    pub damaged: Vec<PathBuf>,
}

/// An archive of the plan to look at.
struct Job {
    src: PathBuf,
    linked: Option<Linked>,
    out: PathBuf,
    name: String,
    shown: String,
    len: u64,
}

/// What became of a [`Job`].
#[derive(Default)]
struct Done {
    lines: Vec<String>,
    /// The refit to place, and where the cache keeps it.
    refitted: Option<(PathBuf, PathBuf)>,
    /// The refit in a placed track's folder isn't the one a build put there.
    damaged: bool,
    earlier: bool,
    /// Its kept refit was read ahead of this step.
    ahead: bool,
    /// Its kept refit didn't change since an earlier build read it.
    seen: bool,
    read: u64,
    packed: usize,
}

/// What a worker tells the thread that runs the build, which alone may ask about a cancel and report.
enum Told {
    /// Whether to go on with the job `at`, `done` of `of` fragments into its refit.
    Ask {
        at: usize,
        done: usize,
        of: usize,
        reply: SyncSender<bool>,
    },
    Done {
        at: usize,
        done: Done,
    },
}

/// Holds back an archive until those in flight leave it room within [`IN_FLIGHT`].
#[derive(Default)]
pub(super) struct Budget {
    held: Mutex<u64>,
    freed: Condvar,
}

/// How the archives of a build are worked on side by side.
#[derive(Default)]
pub(super) struct Side {
    /// No drive loses time to reading from many places at once. An archive then only takes its room while it is
    /// refitted: comparing one with what an earlier build kept holds next to nothing of it.
    pub seekless: bool,
    pub budget: Budget,
}

impl Side {
    fn of(jobs: &[Job], cache: &Path) -> Self {
        let folders = jobs.iter().filter_map(|j| j.src.parent()).chain([cache]);
        Self {
            seekless: crate::parallel::readers(folders) > 1,
            budget: Budget::default(),
        }
    }

    fn at_once(&self) -> usize {
        match self.seekless {
            true => AT_ONCE_SEEKLESS,
            false => AT_ONCE,
        }
    }
}

pub(super) struct Room<'a> {
    budget: &'a Budget,
    weight: u64,
}

impl Budget {
    pub(super) fn take(&self, len: u64) -> Room<'_> {
        let weight = len.min(REFIT_BATCH);
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        while *held + weight > IN_FLIGHT {
            held = self.freed.wait(held).unwrap_or_else(|e| e.into_inner());
        }
        *held += weight;
        Room { budget: self, weight }
    }
}

impl Drop for Room<'_> {
    fn drop(&mut self) {
        *self.budget.held.lock().unwrap_or_else(|e| e.into_inner()) -= self.weight;
        self.budget.freed.notify_all();
    }
}

fn ask(tell: &Sender<Told>, at: usize, done: usize, of: usize) -> bool {
    let (reply, answer) = sync_channel(1);
    tell.send(Told::Ask { at, done, of, reply }).is_ok() && answer.recv().unwrap_or(false)
}

/// Looks at the archive of `job` and packs its frames again to `out`, or takes what an earlier build kept.
fn one(
    job: &Job,
    cache: &Path,
    side: &Side,
    ahead: &Ahead,
    go_on: &mut dyn FnMut(usize, usize) -> bool,
) -> Done {
    let Job {
        src,
        linked,
        out,
        name,
        len,
        ..
    } = job;
    let mut made = Done::default();
    let archives = cache.join(crate::cache::ARCHIVES_DIR);
    let track = placement(src, cache);
    if track.is_some() {
        let times = digests::times_of(src);
        let intact = archive_entry::stands_in(src, &refit_stamp(), |path| {
            let seen = archive_entry::seen(path).filter(|_| crate::durable::damaged(path).is_none());
            made.seen = seen.is_some();
            seen.or_else(|| {
                let sum = ahead.sum(path);
                made.ahead = sum.is_some();
                sum
            })
            .or_else(|| {
                made.read += len;
                archive_entry::sum(path)
            })
        });
        if let Some(intact) = intact {
            if let Some(times) =
                times.filter(|t| intact && !made.seen && digests::settled(t, digests::SETTLED))
            {
                archive_entry::mark_seen(src, times);
            }
            made.earlier = true;
            made.damaged = !intact;
            made.refitted = intact.then(|| (src.clone(), src.clone()));
            return made;
        }
    }
    let id = match contents(src, linked.as_ref(), cache, &archives, name, &mut made.read) {
        Ok(Contents::Known(id)) => id,
        Ok(Contents::Nothing { earlier }) => {
            made.earlier = earlier;
            return made;
        }
        Err(e) => {
            made.lines.push(format!("frames: {name}: left as it is: {e}"));
            return made;
        }
    };
    let key = frames_key(&id, name);
    let (mut looked, mut partly, mut packed) = (false, false, 0);
    let edit = |lines: &mut Vec<String>| {
        looked = true;
        let dir = out.parent().expect("has parent");
        std::fs::create_dir_all(dir).map_err(io_err(dir))?;
        let _room = side.seekless.then(|| side.budget.take(*len));
        let did = ErpFile::open(src)?.refit(out, go_on)?;
        partly = !did.kept.is_empty();
        packed = did.fitted;
        if did.fitted > 0 {
            lines.push(format!(
                "frames: {name}: {} zstd frame(s) packed again",
                did.fitted
            ));
        }
        for kept in did.kept.iter().take(NAMED) {
            lines.push(format!("frames: {name}: kept as it is: {kept}"));
        }
        if did.kept.len() > NAMED {
            lines.push(format!(
                "frames: {name}: {} more kept as they are",
                did.kept.len() - NAMED
            ));
        }
        Ok(did.fitted)
    };
    let mut known = false;
    let link = |entry: &ArchiveEntry, out: &Path| {
        let sum = ahead.sum(entry.path());
        known = sum.is_some();
        let dir = out.parent().expect("has parent");
        std::fs::create_dir_all(dir).is_ok()
            && match sum {
                Some(sum) => entry.link_summed(out, |_| Some(sum)),
                None => entry.link_to(out),
            }
    };
    let done = cached_edit_linked(&archives, Some(&key), out, &mut made.lines, edit, link);
    // A frame kept for want of memory gets another try, so such a result is not reused.
    if partly {
        std::fs::remove_file(record(&archives, &key)).ok();
    }
    mark(&archives, &key);
    made.earlier = !looked;
    made.ahead = known && !looked;
    made.packed = packed;
    if packed > 0 {
        made.read += len;
    }
    match done {
        Ok(0) => {}
        Ok(_) => {
            // Keeping an archive and linking a kept one out both read it through for its checksum.
            if !made.ahead {
                made.read += std::fs::metadata(out).map_or(0, |m| m.len());
            }
            // The placed archive has no use any more, and takes the space of a second one.
            let entry = ArchiveEntry::at(&archives, &key);
            made.refitted = Some(
                match track.is_some() && !partly && entry.stand_in(src, &refit_stamp()) {
                    true => {
                        std::fs::remove_file(out).ok();
                        (src.clone(), src.clone())
                    }
                    false => (out.clone(), entry.path().to_path_buf()),
                },
            );
        }
        Err(e) => made.lines.push(format!("frames: {name}: left as it is: {e}")),
    }
    made
}

/// Runs [`one`] for every job, several at a time as `side` says, and gives the results in the order of the jobs, with
/// what stopped it. A job the stop kept from running has none.
fn run_all(
    jobs: &[Job],
    cache: &Path,
    side: &Side,
    ahead: &Ahead,
    cancel: &dyn Fn() -> Result<()>,
) -> (Vec<Option<Done>>, Option<Error>) {
    let next = AtomicUsize::new(0);
    let total: u64 = jobs.iter().map(|j| j.len).sum();
    let mut reached = vec![0; jobs.len()];
    let mut results: Vec<Option<Done>> = jobs.iter().map(|_| None).collect();
    let mut stopped = None;
    std::thread::scope(|s| {
        let (tell, told) = channel();
        for _ in 0..side.at_once().min(jobs.len()) {
            let (tell, next) = (tell.clone(), &next);
            s.spawn(move || {
                loop {
                    let at = next.fetch_add(1, Relaxed);
                    let Some(job) = jobs.get(at) else { break };
                    let _room = (!side.seekless).then(|| side.budget.take(job.len));
                    if !ask(&tell, at, 0, 0) {
                        break;
                    }
                    let done = one(job, cache, side, ahead, &mut |done, of| ask(&tell, at, done, of));
                    if tell.send(Told::Done { at, done }).is_err() {
                        break;
                    }
                }
            });
        }
        drop(tell);
        let mut shown = "";
        let report = |reached: &[u64]| {
            let done: u64 = reached.iter().sum();
            crate::now_counting(
                "preparing the track's data (MB)",
                (done >> 20) as usize,
                (total >> 20) as usize,
            );
        };
        for message in told {
            match message {
                Told::Ask { at, done, of, reply } => {
                    if stopped.is_none() {
                        stopped = cancel().err();
                    }
                    if stopped.is_none() && of > 0 {
                        if shown != jobs[at].shown {
                            shown = &jobs[at].shown;
                            crate::now_doing(format!("preparing {shown} for the game"));
                        }
                        reached[at] = jobs[at].len * done as u64 / of as u64;
                        report(&reached);
                    }
                    reply.send(stopped.is_none()).ok();
                }
                Told::Done { at, done } => {
                    reached[at] = jobs[at].len;
                    report(&reached);
                    results[at] = Some(done);
                }
            }
        }
    });
    (results, stopped)
}

/// Packs the frames of the archives in the plan of `built` again, unless it is not `on`. `cache` is the store's
/// cache folder and `owner` tells where a game file and its source come from.
#[cfg(test)]
pub(super) fn fit_frames(
    built: &mut Built,
    cache: &Path,
    on: bool,
    owner: &dyn Fn(&str, &Path) -> Option<Owner>,
    cancel: &dyn Fn() -> Result<()>,
) -> Result<()> {
    fit_frames_as(built, cache, on, None, owner, cancel)
}

/// [`fit_frames`] side by side as `side` says, or as the drives do.
#[cfg(test)]
pub(super) fn fit_frames_as(
    built: &mut Built,
    cache: &Path,
    on: bool,
    side: Option<Side>,
    owner: &dyn Fn(&str, &Path) -> Option<Owner>,
    cancel: &dyn Fn() -> Result<()>,
) -> Result<()> {
    fit_frames_ahead(built, cache, on, side, &Ahead::default(), owner, cancel).map(drop)
}

/// [`fit_frames_as`] with the checksums taken `ahead`; the refits it placed.
pub(super) fn fit_frames_ahead(
    built: &mut Built,
    cache: &Path,
    on: bool,
    side: Option<Side>,
    ahead: &Ahead,
    owner: &dyn Fn(&str, &Path) -> Option<Owner>,
    cancel: &dyn Fn() -> Result<()>,
) -> Result<Refits> {
    let Built {
        plan,
        overlay,
        lines,
        linked,
        ..
    } = built;
    if !on {
        lines.push(format!("frames: left as they are, {OFF_ENV}=0"));
        return Ok(Refits::default());
    }
    let started = Instant::now();
    let erp = |rel: &str| rel.to_ascii_lowercase().ends_with(".erp");
    let mut taken = HashSet::new();
    let archives: Vec<(&String, &PathBuf)> = plan
        .data
        .iter()
        .chain(plan.added.iter())
        .filter(|(rel, _)| erp(rel))
        .collect();
    let lens = over_files(&archives, LOOKING, |(_, src)| {
        std::fs::metadata(src).map_or(0, |m| m.len())
    });
    let jobs: Vec<Job> = archives
        .into_iter()
        .zip(lens)
        .enumerate()
        .map(|(at, ((rel, src), len))| {
            let (name, shown) = match owner(rel, src) {
                Some(o) => (format!("{}: {rel}", o.addon), o.shown),
                None => (rel.clone(), rel.clone()),
            };
            // Jobs run side by side, so no two may write one file: a path both replaced and added, or two that
            // differ in case alone, would.
            let out = match taken.insert(rel.to_ascii_lowercase()) {
                true => overlay.join("frames").join(rel),
                false => overlay.join(format!("frames-again/{at}")).join(rel),
            };
            Job {
                src: src.clone(),
                linked: linked.get(src).cloned(),
                out,
                name,
                shown,
                len,
            }
        })
        .collect();
    let side = side.unwrap_or_else(|| Side::of(&jobs, cache));
    let (done, stopped) = run_all(&jobs, cache, &side, ahead, cancel);
    let seen = done.iter().flatten().count();
    let earlier = done.iter().flatten().filter(|d| d.earlier).count();
    let before = done.iter().flatten().filter(|d| d.ahead).count();
    let unchanged = done.iter().flatten().filter(|d| d.seen).count();
    crate::diagnostics::phases::note(format!(
        "frames: {seen} of {} archive(s) of {} MiB in {} ms: {earlier} from earlier builds, {before} of them read ahead and {unchanged} unchanged since, {} looked at, {} MiB read in full, {} zstd frame(s) packed again",
        jobs.len(),
        jobs.iter().map(|j| j.len).sum::<u64>() >> 20,
        started.elapsed().as_millis(),
        seen - earlier,
        done.iter().flatten().map(|d| d.read).sum::<u64>() >> 20,
        done.iter().flatten().map(|d| d.packed).sum::<usize>(),
    ));
    if let Some(e) = stopped {
        return Err(e);
    }
    let places = plan
        .data
        .iter_mut()
        .chain(plan.added.iter_mut())
        .filter(|(rel, _)| erp(rel));
    let mut placed = Refits::default();
    for ((_, src), made) in places.zip(done.into_iter().flatten()) {
        lines.extend(made.lines);
        if made.damaged
            && let Some(dir) = placement(src, cache)
            && !placed.damaged.iter().any(|d| d == dir)
        {
            placed.damaged.push(dir.to_path_buf());
        }
        if let Some((out, kept)) = made.refitted {
            *src = out;
            placed
                .refits
                .extend(kept.strip_prefix(cache).ok().map(Path::to_path_buf));
        }
    }
    Ok(placed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::durable::tests::{archive_of, zero_in_place};
    use swofty_formats::erp::{Fragment, Resource, STORED};

    #[test]
    fn the_record_of_nothing_to_pack_does_not_pass_a_damaged_archive() {
        let dir = std::env::temp_dir().join(format!("swofty-frames-damaged-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        let cache = dir.join("cache");
        let archives = cache.join(crate::cache::ARCHIVES_DIR);
        std::fs::create_dir_all(&cache).unwrap();
        let src = cache.join("a.erp");
        let resource = Resource {
            name: "eaid://t/a".into(),
            kind: swofty_formats::erp::kind("UILayout").unwrap(),
            unk: vec![0; 4],
            fragments: vec![Fragment::new(*b"temp", 64, 0x10, STORED, vec![5; 64])],
            hash: [0; 16],
        };
        std::fs::write(&src, archive_of(vec![resource])).unwrap();
        let look = || contents(&src, None, &cache, &archives, "a.erp", &mut 0);
        assert!(matches!(look(), Ok(Contents::Nothing { earlier: false })));
        assert!(matches!(look(), Ok(Contents::Nothing { earlier: true })));
        zero_in_place(&src, 0);
        assert!(look().is_err());
        std::fs::remove_dir_all(&dir).ok();
    }
}
