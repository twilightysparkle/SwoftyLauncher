use std::path::Path;

use super::buildhash::BuildHash;
use crate::addons::builtin::{CORE_ID, CORE_INTRO, stage_intro};
use crate::addons::settings::{OnAddons, render_ops};
use crate::asset::other_game;
use crate::asset::{AssetOp, FileKind, FileOp, OpFile};
use crate::dbedit::driver_manager;
use crate::erp::unsupported;
use crate::manifest::AddonManifest;
use crate::profile::Profile;
use crate::store::Store;
use crate::{Error, Result, io_err};

pub(super) fn render_file(
    path: &Path,
    kind: FileKind,
    m: &AddonManifest,
    p: &Profile,
    on: &OnAddons,
    hash: &mut BuildHash,
) -> Result<OpFile> {
    let doc = render_doc(path, m, p, on)?;
    hash.json(&doc);
    OpFile::from_value(doc, kind).map_err(json_at(path))
}

/// The core's startup intro ops with the `startup_intro` setting on, and whether it is: the build leaves them
/// out while it is off, and a fingerprint counts them either way, as each player picks their own intro. The
/// video is staged in the core's cache folder, which the `file.put` reads.
pub(super) fn core_intro(
    store: &Store,
    m: &AddonManifest,
    p: &Profile,
    on: &OnAddons,
    hash: &mut BuildHash,
) -> Result<(OpFile, bool)> {
    let render = |p: &Profile| -> Result<OpFile> {
        let mut doc = serde_json::from_str(CORE_INTRO).expect("the built-in intro ops are JSON");
        render_ops(&mut doc, m, p, on)?;
        Ok(OpFile::from_value(doc, FileKind::Assets).expect("the built-in intro ops are valid"))
    };
    stage_intro(&store.addon_cache_dir(CORE_ID))?;
    let file = render(p)?;
    hash.json(&file);
    if !file.ops.is_empty() {
        return Ok((file, true));
    }
    let mut shown = p.clone();
    if let Some(values) = shown.options.get_mut(CORE_ID) {
        values.remove("startup_intro");
    }
    Ok((render(&shown)?, false))
}

/// One of an addon's op files as a build reads it, with its option
/// templating filled from the profile's settings and the `when`s checked against the addons on.
pub fn read_op_file(
    path: &Path,
    kind: FileKind,
    m: &AddonManifest,
    p: &Profile,
    on: &OnAddons,
) -> Result<OpFile> {
    OpFile::from_value(render_doc(path, m, p, on)?, kind).map_err(json_at(path))
}

fn render_doc(path: &Path, m: &AddonManifest, p: &Profile, on: &OnAddons) -> Result<serde_json::Value> {
    let raw = std::fs::read(path).map_err(io_err(path))?;
    let mut doc = serde_json::from_slice(&raw).map_err(json_at(path))?;
    render_ops(&mut doc, m, p, on)?;
    Ok(doc)
}

fn json_at(path: &Path) -> impl FnOnce(serde_json::Error) -> Error + '_ {
    move |source| Error::Json {
        path: path.to_owned(),
        source,
    }
}

/// A DB Editor package's ops, generated from its `dbedit.json` rather than
/// read from its `database.json`, and the Driver Manager drivers its values pick.
pub(super) fn package_ops(store: &Store, id: &str) -> Result<(OpFile, Vec<String>)> {
    let edits = crate::dbedit::package::Package::open(store, id)?.edits;
    let ops = edits.to_ops();
    let file = OpFile {
        schema_version: ops.schema_version,
        fields: ops.fields,
        strict: ops.strict,
        side_data: ops.side_data,
        ops: ops.ops.into_iter().map(AssetOp::Db).collect(),
    };
    Ok((file, driver_manager::picks(&edits)))
}

/// Drops the ops [`AssetOp::refusal`] refuses from an addon's op file `at`, each with a warning naming the addon, the
/// file and the entry.
pub(super) fn refuse_placements(id: &str, at: &str, ops: &mut Vec<AssetOp>, warnings: &mut Vec<String>) {
    refuse_by(id, at, ops, |op| op, warnings);
}

pub(super) fn refuse_by<T>(
    id: &str,
    at: &str,
    ops: &mut Vec<T>,
    op: impl Fn(&T) -> &AssetOp,
    warnings: &mut Vec<String>,
) {
    ops.retain(|o| match op(o).refusal() {
        Some(why) => {
            warnings.push(format!("{id}: {at}: refused {why}"));
            false
        }
        None => true,
    });
}

/// When the `file.put`s in an addon's op `lists` put F1 25's packed game data and the files they put are made for
/// another F1 game, takes every `file.put` out of them, and gives the warning that names the addon `name`.
pub(super) fn leave_out_other_game(name: &str, lists: &mut [&mut Vec<AssetOp>]) -> Option<String> {
    let targets: Vec<String> = lists
        .iter()
        .flat_map(|ops| ops.iter())
        .filter_map(|op| match op {
            AssetOp::File(FileOp::Put { target, .. }) => Some(target.clone()),
            _ => None,
        })
        .collect();
    let packed = other_game::packed_in(targets.iter().map(String::as_str));
    if packed.is_empty() {
        return None;
    }
    let other = other_game::made_for(targets.iter().map(String::as_str))?;
    for ops in lists.iter_mut() {
        ops.retain(|op| !matches!(op, AssetOp::File(_)));
    }
    Some(format!(
        "{name} is made for {}, not F1 25 (it has {}), and it replaces {}, F1 25's packed game data, which F1 25 \
         can't start with replaced; the build left out all {} of its files. Turn {name} off in the profile",
        other.game,
        other.sign,
        packed.join(" and "),
        targets.len()
    ))
}

pub(super) fn unbuilt<'a>(ops: impl IntoIterator<Item = &'a AssetOp>) -> Option<&'static str> {
    ops.into_iter().find_map(|op| match op {
        AssetOp::Erp(op) => unsupported(op),
        _ => None,
    })
}
