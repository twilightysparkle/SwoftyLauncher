use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use swofty_formats::erp::{Entry, ErpFile, Resource};

use crate::asset::{AssetOp, FileOp, Op, Origin};
use crate::build::buildhash::BuildHash;
use crate::build::files::{cached_edit, edit_key, identity};
use crate::build::run::Run;
use crate::build::tracks::left_over;
use crate::build::{Built, source_dir};
use crate::game_folder::baseline::Baseline;
use crate::planner::Planner;
use crate::{Error, Result, io_err};

/// `0` places the shader archives imported mods put whole as they are, without the game's resources they lack.
const SWITCH: &str = "SWOFTY_SHADER_MERGE";
const SHADER: &str = "GfxNeFxResource";

/// A shader archive a build completed with the game's resources: the addon that puts it and the file to place.
pub(in crate::games::f1_25::build) struct Merged {
    pub origin: Origin,
    pub path: PathBuf,
}

/// The completed shader archives, by their game path in lowercase.
pub(in crate::games::f1_25::build) type Shaders = BTreeMap<String, Merged>;

/// How the shaders of the game's archive are in a mod's copy of it.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Shader {
    Same,
    Missing(String),
    Differs(String),
}

/// Whether the archives are completed: unless the switch is `0` in the game's environment, where `launch.env` in
/// config.json overrides the launcher's own environment.
fn wanted(launch_env: &BTreeMap<String, String>, own: Option<&str>) -> bool {
    launch_env
        .get(SWITCH)
        .map(String::as_str)
        .or(own)
        .is_none_or(|v| v.trim() != "0")
}

fn on(run: Run) -> bool {
    wanted(
        &run.store.config().launch.env,
        std::env::var(SWITCH).ok().as_deref(),
    )
}

/// Whether the game path `rel` is an archive the game loads its shaders from.
fn shader_archive(rel: &str) -> bool {
    let rel = rel.to_ascii_lowercase();
    rel.starts_with("shader_package") && rel.contains('/') && rel.ends_with(".erp")
}

/// The game's own copy of `rel`, however it is spelled; None when the game folder has none, or only the one an
/// earlier session placed.
fn stock(run: Run, rel: &str) -> Option<PathBuf> {
    let baseline = Baseline::load_or_new(&run.store.root, &run.game.identity).ok();
    let recorded = baseline
        .as_ref()
        .and_then(|b| b.files.keys().find(|k| k.eq_ignore_ascii_case(rel)));
    let path = match recorded {
        Some(real) => run.original(real),
        None if left_over(run.store, run.game, rel) => return None,
        None => run.game.dir.join(rel),
    };
    path.is_file().then_some(path)
}

/// Puts into the build hash what [`complete`] reads besides the mods' files: the switch and the game's copy of
/// each shader archive an imported mod puts whole.
pub(in crate::games::f1_25::build) fn stamp(hash: &mut BuildHash, run: Run, planner: &Planner) {
    let mut any = false;
    for (origin, _, target) in planner.file_puts() {
        if !shader_archive(target) || !run.imported(&origin.addon) {
            continue;
        }
        any = true;
        match stock(run, target) {
            Some(path) => hash.stamp(&format!("shaders {target}"), &path),
            None => hash.update(format!("shaders {target}|none;")),
        }
    }
    if any && !on(run) {
        hash.update("shader merge off;");
    }
}

/// Adds to each shader archive an imported mod puts whole the resources of the game's copy it lacks, so the game
/// keeps its own shader. The importer makes such a put when the game folder lacked the archive. The mod's
/// resources stay as they are and its file isn't changed; an archive that can't be completed is placed as the
/// mod has it.
pub(super) fn complete(built: &mut Built, run: Run, file_ops: &[Op]) -> Result<Shaders> {
    let mut last = BTreeMap::new();
    for op in file_ops {
        if let AssetOp::File(FileOp::Put { source, target }) = &op.op
            && shader_archive(target)
        {
            last.insert(target.to_ascii_lowercase(), (&op.origin, source, target));
        }
    }
    let on = on(run);
    let mut done = Shaders::new();
    for (key, (origin, source, target)) in last {
        if !run.imported(&origin.addon) {
            continue;
        }
        run.cancel()?;
        let src = source.resolve(&source_dir(run.store, &origin.addon, source.root))?;
        let name = run.origin_name(&origin.to_string());
        let who = format!("shader archive: {target}: {origin} puts the whole file");
        let Some(game) = stock(run, target) else {
            built.lines.push(format!(
                "{who}; the game folder has no copy to compare it with, left as it is"
            ));
            continue;
        };
        let out = built.overlay.join("shader-merge").join(&key);
        let cache = run.store.root.join("cache").join(crate::cache::ARCHIVES_DIR);
        let (line, warning, path) = match one(&src, &game, &out, &cache, on) {
            Ok(One {
                resources,
                shader,
                lacks,
                merged,
            }) => {
                let state = match &shader {
                    Shader::Same => "it carries the game's shader".to_owned(),
                    Shader::Missing(uri) => format!("it lacks the game's shader {uri}"),
                    Shader::Differs(uri) => {
                        format!("its shader {uri} isn't the installed game's, the mod's is used")
                    }
                };
                let (rest, path) = match merged {
                    _ if lacks == 0 => ("nothing to add".to_owned(), None),
                    Ok(true) => (
                        format!("{lacks} resource(s) it lacks kept from the game's copy"),
                        Some(out),
                    ),
                    Ok(false) => (
                        format!("{lacks} resource(s) it lacks not added, {SWITCH}=0"),
                        None,
                    ),
                    Err(e) => (
                        format!("{lacks} resource(s) it lacks not added, left as it is: {e}"),
                        None,
                    ),
                };
                let warning = matches!(shader, Shader::Differs(_)).then(|| {
                    format!(
                        "{name}: {target} has another shader than the installed F1 25. If the game doesn't start or \
                         cars look wrong, turn {name} off"
                    )
                });
                (
                    format!("{who} with {resources} resource(s); {state}; {rest}"),
                    warning,
                    path,
                )
            }
            Err(e) => (format!("{who}; not compared, left as it is: {e}"), None, None),
        };
        built.lines.push(line);
        built.warnings.extend(warning);
        if let Some(path) = path {
            done.insert(
                key,
                Merged {
                    origin: origin.clone(),
                    path,
                },
            );
        }
    }
    Ok(done)
}

/// What [`one`] found in a mod's archive: how many resources it has, how the game's shaders are in it, how many
/// of the game's resources it lacks, and whether they were added.
struct One {
    resources: usize,
    shader: Shader,
    lacks: usize,
    merged: Result<bool>,
}

fn one(src: &Path, game: &Path, out: &Path, cache: &Path, on: bool) -> Result<One> {
    let ours = ErpFile::open(src)?;
    let stock = ErpFile::open(game)?;
    let shader = compare(&ours, &stock)?;
    let lacks: Vec<&Resource> = stock
        .erp
        .resources
        .iter()
        .filter(|r| !holds(&ours, &r.name))
        .collect();
    let merged = match on && !lacks.is_empty() {
        true => {
            let key = identity(src)
                .zip(identity(game))
                .map(|(a, b)| edit_key("shaders", &format!("{a}|{b}")));
            let add = |_: &mut Vec<String>| merge(&ours, &stock, &lacks, out);
            cached_edit(cache, key.as_deref(), out, &mut Vec::new(), add).map(|_| true)
        }
        false => Ok(false),
    };
    Ok(One {
        resources: ours.erp.resources.len(),
        shader,
        lacks: lacks.len(),
        merged,
    })
}

fn holds(file: &ErpFile, name: &str) -> bool {
    file.erp.resources.iter().any(|r| r.name == name)
}

/// How the game's shaders are in the mod's archive; a missing one counts before one that differs.
fn compare(ours: &ErpFile, stock: &ErpFile) -> Result<Shader> {
    let mut found = Shader::Same;
    for theirs in stock.erp.resources.iter().filter(|r| r.kind() == SHADER) {
        let Some(mine) = ours.erp.resources.iter().find(|r| r.name == theirs.name) else {
            return Ok(Shader::Missing(theirs.name.clone()));
        };
        let same = mine.kind == theirs.kind
            && mine.unk == theirs.unk
            && mine.fragments.len() == theirs.fragments.len()
            && ours.load(mine)?.content_hash()? == stock.load(theirs)?.content_hash()?;
        if !same && found == Shader::Same {
            found = Shader::Differs(theirs.name.clone());
        }
    }
    Ok(found)
}

/// Writes to `out` the game's resources in `lacks`, then all of the mod's; how many were added.
fn merge(ours: &ErpFile, stock: &ErpFile, lacks: &[&Resource], out: &Path) -> Result<usize> {
    if ours.erp.version != stock.erp.version {
        return Err(Error::Other(format!(
            "the mod's archive has format {}, the game's {}",
            ours.erp.version, stock.erp.version
        )));
    }
    let mut entries = Vec::with_capacity(lacks.len() + ours.erp.resources.len());
    for r in lacks {
        entries.push(Entry::Owned(stock.load(r)?));
    }
    entries.extend(ours.erp.resources.iter().map(Entry::Copy));
    let dir = out.parent().expect("has parent");
    std::fs::create_dir_all(dir).map_err(io_err(dir))?;
    ours.write(entries, out)?;
    let written = ErpFile::open(out)?.erp.resources.len();
    let expected = lacks.len() + ours.erp.resources.len();
    if written != expected {
        return Err(Error::Other(format!(
            "the merged archive has {written} resource(s) instead of {expected}"
        )));
    }
    Ok(lacks.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_json_decides_before_the_launcher_s_own_environment() {
        let config = |v: &str| BTreeMap::from([(SWITCH.to_owned(), v.to_owned())]);
        assert!(wanted(&BTreeMap::new(), None));
        assert!(wanted(&BTreeMap::new(), Some("1")));
        assert!(!wanted(&BTreeMap::new(), Some("0")));
        assert!(!wanted(&config("0"), None));
        assert!(!wanted(&config(" 0 "), Some("1")));
        assert!(wanted(&config("1"), Some("0")));
    }

    #[test]
    fn only_archives_in_a_shader_folder_count() {
        assert!(shader_archive(
            "shader_package_2025/vehicle_metallic_paint.nefx2.sm51.erp"
        ));
        assert!(shader_archive("Shader_Package_2025/a.ERP"));
        assert!(!shader_archive("2025_asset_groups/shader_package/a.erp"));
        assert!(!shader_archive("shader_package_2025/a.bin"));
        assert!(!shader_archive("shader_package.erp"));
    }
}
