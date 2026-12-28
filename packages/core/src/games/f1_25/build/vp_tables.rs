//! The AI velocity tables of a track whose 2025 data has another number of steps than its 2026 data, such as
//! Madring's: the older cars' racing line braking zones and simulated laps follow the older, shorter layout. Each
//! table of that layout, the game's own and those the build puts in the game, gets its laps rebuilt from the
//! 2026 table.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use swofty_formats::erp::{Entry, ErpFile, Packer};

use super::Pipeline;
use super::files::{cached_edit, edit_key, identity};
use super::tracks::{Tracks, is_stock};
use crate::activation::place::{ASSET_ROOT, STOCK_AI};
use crate::activation::season_ai::length::{lap_steps, refit};
use crate::activation::season_ai::{LATER_AI, STOCK_TEAMS, VP_LEVEL};
use crate::games::f1_25::erp::pack::set_fragment_at;
use crate::install::Plan;
use crate::{Error, Result};

/// The tracks tried first for how a car's laps compare with the 2026 ones.
const REFERENCES: [&str; 2] = ["melbourne", "monza"];
const LATER_PREFIX: &str = "f1_2026";

pub(super) struct Install<'a> {
    /// The game's track folders.
    pub tracks: &'a Path,
    /// The game's own file at a path in the game folder, None when the game has none there.
    pub original: &'a dyn Fn(&str) -> Option<PathBuf>,
    /// Where the steps of the tables read are kept between builds.
    pub steps: &'a Path,
    /// The archive cache.
    pub edits: &'a Path,
    pub out: &'a Path,
    pub packer: &'a Packer,
}

#[derive(Debug, Default)]
pub(super) struct Rebuilt {
    /// The game files to put, by their path in the game folder.
    pub files: Vec<(String, PathBuf)>,
    pub lines: Vec<String>,
    pub warnings: Vec<String>,
}

fn rel(track: &str, package: &str, team: &str) -> String {
    format!("{ASSET_ROOT}/environment_package/tracks/{track}/ai/{package}/{team}/{team}.erp")
}

/// The track, package and team of a team's AI archive.
fn parts(rel: &str) -> Option<(String, String, String)> {
    let lower = rel.replace('\\', "/").to_ascii_lowercase();
    let rest = lower.strip_prefix(&format!("{ASSET_ROOT}/environment_package/tracks/"))?;
    match rest.split('/').collect::<Vec<_>>()[..] {
        [track, "ai", package, team, file] if file.strip_suffix(".erp") == Some(team) => {
            Some((track.into(), package.into(), team.into()))
        }
        _ => None,
    }
}

fn folders(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    names.sort();
    names
}

/// The length of the velocity table in the archive at `path`, read from the archive's index alone.
fn table_size(path: &Path) -> Option<u64> {
    let file = ErpFile::open(path).ok()?;
    let table = file
        .erp
        .resources
        .iter()
        .find(|r| r.name.ends_with(".vp_times"))?;
    Some(table.fragments.first()?.size)
}

fn table(path: &Path) -> Result<Vec<u8>> {
    let file = ErpFile::open(path)?;
    let table = file.erp.resources.iter().find(|r| r.name.ends_with(".vp_times"));
    let table = table.ok_or_else(|| Error::Map(format!("{}: no velocity table", path.display())))?;
    let fragment = file.load(table)?;
    let data = fragment.fragments.first().map(|f| f.data()).transpose()?;
    data.ok_or_else(|| Error::Map(format!("{}: an empty velocity table", path.display())))
}

/// The length and lap steps of each table read, by the file's identity.
#[derive(Default)]
struct Steps {
    known: BTreeMap<String, (u64, usize)>,
    changed: bool,
}

impl Steps {
    fn load(at: &Path) -> Self {
        let known = std::fs::read(at)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Self {
            known,
            changed: false,
        }
    }

    fn of(&mut self, path: &Path) -> Option<(u64, usize)> {
        let id = identity(path)?;
        if let Some(known) = self.known.get(&id) {
            return Some(*known);
        }
        let data = table(path).ok()?;
        let read = (data.len() as u64, lap_steps(&data)?);
        self.known.insert(id, read);
        self.changed = true;
        Some(read)
    }

    fn save(&self, at: &Path) {
        if self.changed && at.parent().is_some_and(|d| std::fs::create_dir_all(d).is_ok()) {
            std::fs::write(at, serde_json::to_vec(&self.known).expect("json")).ok();
        }
    }
}

/// A table to rebuild, with the files it is rebuilt from.
struct Job {
    track: String,
    name: String,
    rel: String,
    own: PathBuf,
    target: PathBuf,
    reference: PathBuf,
    reference_target: PathBuf,
    want: usize,
}

/// Writes `own` to `out` with its table rebuilt; 0 when the tables don't allow it.
fn write(job: &Job, out: &Path, packer: &Packer) -> Result<usize> {
    let file = ErpFile::open(&job.own)?;
    let Some(table_at) = file.erp.resources.iter().find(|r| r.name.ends_with(".vp_times")) else {
        return Ok(0);
    };
    let rebuilt = refit(
        &table(&job.own)?,
        &table(&job.target)?,
        &table(&job.reference)?,
        &table(&job.reference_target)?,
    );
    let Some(data) = rebuilt else {
        return Ok(0);
    };
    let mut changed = file.load(table_at)?;
    set_fragment_at(packer, &mut changed, 0, &data, VP_LEVEL)?;
    let entries = file
        .erp
        .resources
        .iter()
        .map(|r| match r.name == changed.name {
            true => Entry::Owned(changed.clone()),
            false => Entry::Copy(r),
        })
        .collect();
    let dir = out.parent().expect("has parent");
    std::fs::create_dir_all(dir).map_err(crate::io_err(dir))?;
    file.write(entries, out)?;
    Ok(1)
}

/// The tables to rebuild, at the game's tracks whose own 2025 laps have another number of steps than the 2026
/// ones: those of the AI archives the plan puts there and of the game's own that have the 2025 number. A table of
/// any other length is someone's own layout. The tracks in `skip` are the addons' own and stay as they are.
pub(super) fn rebuild(install: &Install, plan: &Plan, skip: &BTreeSet<String>) -> Result<Rebuilt> {
    let mut done = Rebuilt::default();
    let mut placed: BTreeMap<(String, String, String), (String, PathBuf)> = BTreeMap::new();
    for (rel, src) in plan.data.iter().chain(&plan.added) {
        if let Some(key) = parts(rel) {
            placed.insert(key, (rel.clone(), src.clone()));
        }
    }
    let mut steps = Steps::load(install.steps);
    let original = |track: &str, package: &str, team: &str| (install.original)(&rel(track, package, team));
    let comparable = |track: &str, team: &str| {
        std::iter::once(team)
            .chain(STOCK_TEAMS.iter().copied())
            .find(|t| original(track, LATER_AI, t).is_some())
            .map(str::to_owned)
    };
    let tracks = folders(install.tracks);
    let mut jobs = Vec::new();
    for track in &tracks {
        if skip.contains(&track.to_ascii_lowercase()) {
            continue;
        }
        let first = STOCK_TEAMS.iter().find_map(|t| original(track, LATER_AI, t));
        let Some((_, want)) = first.and_then(|p| steps.of(&p)) else {
            continue;
        };
        let usual = STOCK_TEAMS.iter().find_map(|t| original(track, STOCK_AI, t));
        let Some((usual_size, old)) = usual.and_then(|p| steps.of(&p)) else {
            continue;
        };
        // Only a track whose own 2025 data has another length than its 2026 data is out of date.
        if old == want {
            continue;
        }
        let mut wrong: BTreeMap<(String, String), (String, PathBuf)> = BTreeMap::new();
        for package in folders(&install.tracks.join(track).join("ai")) {
            if package.starts_with(LATER_PREFIX) {
                continue;
            }
            for team in folders(&install.tracks.join(track).join("ai").join(&package)) {
                let Some(path) = original(track, &package, &team) else {
                    continue;
                };
                if steps.of(&path).is_some_and(|(_, n)| n == old) {
                    let at = rel(track, &package, &team);
                    wrong.insert((package.clone(), team), (at, path));
                }
            }
        }
        for ((at, package, team), (rel, src)) in &placed {
            if !at.eq_ignore_ascii_case(track) || package.starts_with(LATER_PREFIX) {
                continue;
            }
            // What the build puts there stands for the game's file, whatever that one holds.
            let key = (package.clone(), team.clone());
            wrong.remove(&key);
            // A table as long as the game's own 2025 one has its layout, so the index is enough.
            let count = match table_size(src) {
                Some(size) if size == usual_size => Some(old),
                Some(_) => steps.of(src).map(|(_, n)| n),
                None => None,
            };
            if count == Some(old) {
                wrong.insert(key, (rel.clone(), src.clone()));
            }
        }
        for ((package, team), (at, own)) in wrong {
            let name = format!("{track}/{package}/{team}");
            let Some(like) = comparable(track, &team) else {
                continue;
            };
            let Some(target) = original(track, LATER_AI, &like) else {
                continue;
            };
            let others = tracks.iter().map(String::as_str);
            let reference = REFERENCES
                .into_iter()
                .chain(others.filter(|t| !REFERENCES.contains(t)))
                .filter(|r| *r != track.as_str() && !skip.contains(&r.to_ascii_lowercase()))
                .find_map(|r| {
                    let key = (r.to_owned(), package.clone(), team.clone());
                    let car = placed.get(&key).map(|(_, src)| src.clone());
                    let car = car.or_else(|| original(r, &package, &team))?;
                    let later = original(r, LATER_AI, &comparable(r, &like)?)?;
                    (steps.of(&car)?.1 == steps.of(&later)?.1).then_some((car, later))
                });
            match reference {
                Some((reference, reference_target)) => jobs.push(Job {
                    track: track.clone(),
                    name,
                    rel: at,
                    own,
                    target,
                    reference,
                    reference_target,
                    want,
                }),
                None => done.warnings.push(format!(
                    "velocity tables: {name} stays as it is: no track has both its table and the 2026 one at one length"
                )),
            }
        }
    }
    steps.save(install.steps);
    let made = crate::parallel::in_parallel(&jobs, swofty_formats::erp::parallelism(), |job| {
        let out = install.out.join(&job.rel);
        let ids: Option<Vec<String>> = [&job.own, &job.target, &job.reference, &job.reference_target]
            .into_iter()
            .map(|p| identity(p))
            .collect();
        let key = ids.map(|ids| edit_key("vp tables", &ids.join("|")));
        let n = cached_edit(install.edits, key.as_deref(), &out, &mut Vec::new(), |_| {
            write(job, &out, install.packer)
        });
        (out, n)
    });
    let mut rebuilt: BTreeMap<(&str, usize), usize> = BTreeMap::new();
    for (job, (out, n)) in jobs.iter().zip(made) {
        match n {
            Ok(0) => done.warnings.push(format!(
                "velocity tables: {} stays as it is: its sets don't line up with the 2026 ones",
                job.name
            )),
            Ok(_) => {
                *rebuilt.entry((&job.track, job.want)).or_default() += 1;
                done.files.push((job.rel.clone(), out));
            }
            Err(e) => done
                .warnings
                .push(format!("velocity tables: {} stays as it is: {e}", job.name)),
        }
    }
    done.lines.extend(rebuilt.into_iter().map(|((track, want), n)| {
        format!("velocity tables: {track}: {n} AI table(s) rebuilt from the 2026 ones to {want} steps")
    }));
    Ok(done)
}

impl Pipeline<'_, '_> {
    pub(super) fn fit_velocity_tables(&mut self, tracks: &Tracks) -> Result<()> {
        let run = self.run;
        let cache = run.store.root.join("cache");
        let folder = run.game.dir.join(ASSET_ROOT).join("environment_package/tracks");
        let install = Install {
            tracks: &folder,
            original: &|rel| is_stock(run, rel).then(|| run.original(rel)),
            steps: &cache.join("vp-tables/steps.json"),
            edits: &cache.join(crate::cache::ARCHIVES_DIR),
            out: &self.built.overlay.join("vp-tables"),
            packer: &run.eager_packer(),
        };
        let skip = tracks
            .kept
            .iter()
            .map(|(_, pkg, _)| pkg.track_code.to_ascii_lowercase())
            .collect();
        let done = rebuild(&install, &self.built.plan, &skip)?;
        for (rel, path) in done.files {
            match self.built.plan.added.contains_key(&rel) {
                true => self.built.plan.added.insert(rel, path),
                false => self.built.plan.data.insert(rel, path),
            };
        }
        self.built.lines.extend(done.lines);
        self.built.warnings.extend(done.warnings);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
