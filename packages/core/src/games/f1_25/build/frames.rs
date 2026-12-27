use std::io::Read;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use swofty_formats::erp::{ErpFile, REFIT_LEVEL};

use super::files::{cached_edit, edit_key, identity};
use super::tracks::Tracks;
use super::{Built, Pipeline};
use crate::game_folder::baseline::hex;
use crate::{Error, Result, io_err};

/// `0` leaves the archives' zstd frames as the addons ship them.
const OFF_ENV: &str = "SWOFTY_FRAME_FIT";
/// How many frames of one archive that stay as they are the build names.
const NAMED: usize = 5;

pub(super) fn off() -> bool {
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
    /// frames runs it out while the session loads. The addon's own file stays as it is.
    pub(super) fn fit_frames(&mut self, tracks: &Tracks) -> Result<()> {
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
        fit_frames(&mut self.built, &cache, !off(), &owner, &|| run.cancel())
    }
}

/// Whether the game file `rel` belongs to the track `code`, which names the file or a folder it is in.
pub(super) fn in_track(rel: &str, code: &str) -> bool {
    rel.split('/').any(|part| {
        let name = part.split_once('.').map_or(part, |(name, _)| name);
        name.eq_ignore_ascii_case(code)
    })
}

/// What the cache takes as the contents of `src`. A file a build made is known by its data, since each build
/// writes it to a folder of its own; None when it has no frame to pack.
fn contents(src: &Path, cache: &Path) -> Result<Option<String>> {
    if !src.starts_with(cache) {
        let id = identity(src).ok_or_else(|| Error::Other(format!("{} can't be read", src.display())));
        return id.map(Some);
    }
    if !ErpFile::open(src)?.needs_refit()? {
        return Ok(None);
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
    Ok(Some(hex(&digest.finalize())))
}

/// Packs the frames of the archives in the plan of `built` again, unless it is not `on`. `cache` is the store's
/// cache folder and `owner` tells where a game file and its source come from.
pub(super) fn fit_frames(
    built: &mut Built,
    cache: &Path,
    on: bool,
    owner: &dyn Fn(&str, &Path) -> Option<Owner>,
    cancel: &dyn Fn() -> Result<()>,
) -> Result<()> {
    let Built {
        plan, overlay, lines, ..
    } = built;
    if !on {
        lines.push(format!("frames: left as they are, {OFF_ENV}=0"));
        return Ok(());
    }
    let archives = cache.join(crate::cache::ARCHIVES_DIR);
    for (rel, src) in plan.data.iter_mut().chain(plan.added.iter_mut()) {
        if !rel.to_ascii_lowercase().ends_with(".erp") {
            continue;
        }
        cancel()?;
        let out = overlay.join("frames").join(rel);
        let (name, shown) = match owner(rel, src) {
            Some(o) => (format!("{}: {rel}", o.addon), o.shown),
            None => (rel.clone(), rel.clone()),
        };
        let id = match contents(src, cache) {
            Ok(Some(id)) => id,
            Ok(None) => continue,
            Err(e) => {
                lines.push(format!("frames: {name}: left as it is: {e}"));
                continue;
            }
        };
        let key = edit_key("frames", &format!("{id}|{name}|{REFIT_LEVEL}"));
        let edit = |lines: &mut Vec<String>| {
            let dir = out.parent().expect("has parent");
            std::fs::create_dir_all(dir).map_err(io_err(dir))?;
            let mut go_on = |done: usize, of: usize| {
                if done == 0 {
                    crate::now_doing(format!("preparing {shown} for the game"));
                }
                crate::now_counting("preparing the track's data", done, of);
                cancel().is_ok()
            };
            let did = ErpFile::open(src)?.refit(&out, &mut go_on)?;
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
        match cached_edit(&archives, Some(&key), &out, lines, edit) {
            Ok(0) => {}
            Ok(_) => *src = out,
            Err(e) => {
                cancel()?;
                lines.push(format!("frames: {name}: left as it is: {e}"));
            }
        }
    }
    Ok(())
}
