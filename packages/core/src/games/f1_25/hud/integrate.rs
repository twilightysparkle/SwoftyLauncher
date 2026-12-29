//! How the composer sits in a profile build: it runs last among the archive changes, starts from the
//! resources as the other addons and the launcher leave them, and its overlay replaces those
//! resources with the same content plus its nodes.

use std::collections::BTreeSet;
use std::path::PathBuf;

use swofty_addon::asset::{AssetOp, Op, Origin};
use swofty_addon::ops::ErpOp;
use swofty_formats::erp::{ErpFile, Packer};
use swofty_formats::pkg::Pkg;

use super::conflict::{self, Conflict, Kind};
use super::{
    Input, Layered, Output, ScreenBase, Stock, TemplateBase, compose_with, dials, screen_build, screen_nodes,
    screens, walk,
};
use crate::erp::ErpBuild;
use crate::store::Store;
use crate::{Error, Result};

/// The display line of the composer's origin in conflict reports and the runtime layering.
pub const ORIGIN: &str = "HUD composer";

/// The name a finding in a change of `origin` blames. Every op of a composed HUD carries the first HUD
/// add-on's origin, so with several of `huds` it is the composed HUD of all of them.
pub fn blamed(origin: &str, huds: &[&str], name: &dyn Fn(&str) -> String) -> String {
    let mut names: Vec<String> = huds.iter().map(|id| name(id)).collect();
    names.sort();
    names.dedup();
    match origin.ends_with(&format!(" ({ORIGIN})")) && names.len() > 1 {
        true => format!("the composed HUD of {}", names.join(", ")),
        false => name(origin),
    }
}

pub struct Context<'a> {
    pub store: &'a Store,
    pub stock: &'a dyn Stock,
    pub base: &'a dyn Fn(&str) -> PathBuf,
    pub baseline: &'a dyn Fn(&str) -> PathBuf,
    pub puts: &'a [String],
    pub name: &'a dyn Fn(&str) -> String,
    /// Whether another addon on in the profile requires the addon, so turning it off only trades the
    /// refusal for a missing requirement.
    pub required: &'a dyn Fn(&str) -> bool,
    /// The build's packer, which reuses the compressed frames of earlier builds.
    pub packer: &'a Packer,
}

pub struct Composed {
    pub output: Output,
    pub ops: Vec<Op>,
    pub lines: Vec<String>,
    pub warnings: Vec<String>,
    /// The warning that HUD customisation closes the game, also in `warnings`.
    pub editor: Option<String>,
}

/// The archives screen records write beyond the dials' (`hud/screens.rs`).
pub const SCREEN_ERPS: [&str; 4] = [
    screens::FLOW_REPLAY,
    screens::FLOW_FRONTEND,
    screens::REPLAY_SCREEN_ERP,
    "2025_asset_groups/ui_package/flow_options.erp",
];

/// The resources the composer writes that `op` changes; empty when it changes none of them. `also`
/// holds the archives of the game screens yield records hide nodes of.
fn touched(
    op: &ErpOp,
    written: &BTreeSet<&str>,
    also: &BTreeSet<String>,
    source: &dyn Fn() -> Option<PathBuf>,
) -> Vec<String> {
    let ours = |erps: &[&str]| {
        erps.iter()
            .any(|e| dials::SCENE_ERPS.contains(e) || SCREEN_ERPS.contains(e) || also.contains(*e))
    };
    let one = |erp: &str, name: &str| match ours(&[erp]) && written.contains(name) {
        true => vec![name.to_owned()],
        false => Vec::new(),
    };
    match op {
        ErpOp::PutResource {
            erp,
            resource,
            rename,
            ..
        }
        | ErpOp::CopyResource {
            erp,
            resource,
            rename,
            ..
        } => one(erp, rename.as_deref().unwrap_or(resource)),
        ErpOp::ReplaceResource { erp, resource, .. }
        | ErpOp::RemoveResource { erp, resource }
        | ErpOp::AddResource { erp, resource, .. }
        | ErpOp::PatchPkg { erp, resource, .. } => one(erp, resource),
        ErpOp::Overlay { erps, .. } => {
            let erps: Vec<&str> = erps.iter().map(String::as_str).collect();
            if !ours(&erps) {
                return Vec::new();
            }
            source()
                .and_then(|p| crate::erp::overlay_names(&p).ok())
                .map(|names| {
                    names
                        .into_iter()
                        .filter(|n| written.contains(n.as_str()))
                        .collect()
                })
                .unwrap_or_default()
        }
        _ => Vec::new(),
    }
}

fn and_list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

fn or_list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

/// The warning for a standings board that races fit and HUD customisation's tree does not: every
/// addon on the board, and the ones whose removal alone brings the tree inside the limit.
pub fn editor_text(name: &dyn Fn(&str) -> String, e: &walk::EditorOver) -> String {
    let ours: Vec<String> = e.addons.iter().map(|a| name(a)).collect();
    let off: Vec<String> = e.off.iter().map(|a| name(a)).collect();
    let what = match off.is_empty() {
        true => format!("some of {}", and_list(&ours)),
        false => or_list(&off),
    };
    format!(
        "{} {} {} too big for HUD customisation (OSD Customization in the pause menu): about {} of the {} slots one screen can hold, and the game closes when it opens. Races show the list as before. Turn {what} off in this profile before you open HUD customisation (it holds the board, {} host scenes of {} walk slots in all, beside about {} slots of the rest of the HUD)",
        and_list(&ours),
        match ours.len() > 1 {
            true => "together make",
            false => "makes",
        },
        screens::board_of("standings"),
        e.board.editor(),
        walk::SLOT_LIMIT,
        e.board.instances(),
        e.board.slots(),
        walk::EDITOR_REST
    )
}

/// One archive change of another addon that the composer builds on.
struct Change<'a> {
    resource: String,
    who: String,
    op: &'a ErpOp,
    addon: &'a str,
}

/// The copy of `resource` an archive change carries, when it carries it whole.
fn copy_of(cx: &Context, c: &Change, resource: &str) -> Option<Pkg> {
    let resolve = |s: &swofty_addon::asset::Source| {
        s.resolve(&crate::build::source_dir(cx.store, c.addon, s.root))
            .ok()
    };
    let from_archive = |path: PathBuf| -> Option<Vec<u8>> {
        let file = ErpFile::open(&path).ok()?;
        let res = file.erp.find(resource).ok()?;
        file.load(res).ok()?.fragments.first()?.data().ok()
    };
    let bytes = match c.op {
        ErpOp::Overlay { source, .. } | ErpOp::PutResource { source, .. } => from_archive(resolve(source)?)?,
        ErpOp::ReplaceResource {
            source, fragment: 0, ..
        } => std::fs::read(resolve(source)?).ok()?,
        _ => return None,
    };
    Pkg::parse(&bytes).ok()
}

/// The names of the addons whose archive changes put the other claim of `c` there: the ones whose
/// copy of the resource holds the conflict's template node, or else every addon that changed it.
fn theirs(cx: &Context, c: &Conflict, changes: &[Change], ours: &[String]) -> Vec<String> {
    let on: Vec<&Change> = changes
        .iter()
        .filter(|ch| ch.resource == c.resource && !ours.contains(&ch.who))
        .collect();
    let holding: Vec<&Change> = match c.node() {
        Some(path) => on
            .iter()
            .copied()
            .filter(|ch| copy_of(cx, ch, &c.resource).is_some_and(|p| conflict::has_node(&p, path)))
            .collect(),
        None => Vec::new(),
    };
    let pick = if holding.is_empty() { on } else { holding };
    conflict::addons_of(pick.iter().map(|ch| ch.who.as_str()))
}

/// The addons of `ids` to suggest turning off: the ones no other addon on requires, or all of them
/// when every one is required.
fn turn_off(cx: &Context, ids: &[String]) -> Vec<String> {
    let free: Vec<String> = ids.iter().filter(|a| !(cx.required)(a)).cloned().collect();
    match free.is_empty() {
        true => ids.to_vec(),
        false => free,
    }
}

/// The refusal of a [`Conflict`], naming the addons whose records claim the part and the addons whose
/// archive changes put the other claim there.
fn conflict_text(cx: &Context, c: &Conflict, changes: &[Change]) -> String {
    let ours: Vec<String> = c.addons.iter().map(|a| (cx.name)(a)).collect();
    let ours = match ours.is_empty() {
        true => vec!["the composed HUD".to_owned()],
        false => ours,
    };
    if let Kind::Package { parts, off, .. } = &c.kind {
        let sized: Vec<String> = parts
            .iter()
            .map(|(a, bytes)| format!("{} ({bytes} bytes)", (cx.name)(a)))
            .collect();
        let free: Vec<String> = turn_off(cx, off).iter().map(|a| (cx.name)(a)).collect();
        let advice = match off.is_empty() {
            true => {
                let loose: Vec<String> = parts
                    .iter()
                    .filter(|(a, _)| !(cx.required)(a))
                    .map(|(a, _)| (cx.name)(a))
                    .collect();
                let several = match loose.is_empty() {
                    true => ours.clone(),
                    false => loose,
                };
                format!(
                    "no single addon brings it under the limit, so turn several of {} off in this profile",
                    and_list(&several)
                )
            }
            false => format!("turn {} off in this profile", or_list(&free)),
        };
        return format!(
            "the HUD elements do not compose: {}; {advice} ({})",
            c.text(&and_list(&sized), ""),
            c.detail("")
        );
    }
    if let Kind::Walk { off, .. } = &c.kind {
        let off: Vec<String> = turn_off(cx, off).iter().map(|a| (cx.name)(a)).collect();
        let what = match off.is_empty() {
            true => format!("some of {}", and_list(&ours)),
            false => or_list(&off),
        };
        return format!(
            "the HUD elements do not compose: {}; turn {what} off in this profile ({})",
            c.text(&and_list(&ours), ""),
            c.detail("")
        );
    }
    let theirs = theirs(cx, c, changes, &ours);
    if theirs.is_empty() {
        return format!(
            "the HUD elements do not compose: {}; turn {} off in this profile and use Send Logs ({})",
            c.text(&and_list(&ours), "another addon"),
            or_list(&ours),
            c.detail("another addon")
        );
    }
    let both: Vec<String> = theirs.iter().chain(&ours).cloned().collect();
    format!(
        "the HUD elements do not compose: {}; turn {} off in this profile ({})",
        c.text(&and_list(&ours), &and_list(&theirs)),
        or_list(&both),
        c.detail(&and_list(&theirs))
    )
}

/// The refusal of a composed file past the size the game addresses, with every addon that changes it
/// and the bytes it brings, largest first, and the ones whose removal alone lets the file fit.
fn on_file(
    mut c: Box<Conflict>,
    mut parts: Vec<(String, usize)>,
    fits: &dyn Fn(&str) -> bool,
) -> Box<Conflict> {
    parts.sort_by_key(|p| std::cmp::Reverse(p.1));
    let off: Vec<String> = parts
        .iter()
        .filter(|(a, _)| fits(a))
        .map(|(a, _)| a.clone())
        .collect();
    c.addons = parts.iter().map(|(a, _)| a.clone()).collect();
    if let Kind::Package { parts: p, off: o, .. } = &mut c.kind {
        *p = parts;
        *o = off;
    }
    c
}

struct Layer<'a> {
    scratch: ErpBuild<'a>,
    changes: Vec<Change<'a>>,
    lines: Vec<String>,
    warnings: Vec<String>,
}

/// The scratch build the composer reads its resources from: the archives other addons replace whole
/// and their changes to what the composer writes, leaving out the changes of `skip`.
fn layer<'a>(
    cx: &Context<'a>,
    erp_ops: &'a [Op],
    written: &BTreeSet<&str>,
    screen_erps: &BTreeSet<String>,
    huds: &[String],
    skip: Option<&str>,
) -> Result<Layer<'a>> {
    let mut scratch = ErpBuild::new(cx.base)
        .with_baseline(cx.baseline)
        .with_packer(cx.packer.clone());
    let mut lines = Vec::new();
    let mut warnings = Vec::new();
    for rel in cx.puts.iter().filter(|r| {
        dials::SCENE_ERPS.contains(&r.as_str())
            || SCREEN_ERPS.contains(&r.as_str())
            || screen_erps.contains(*r)
    }) {
        scratch.load(rel)?;
        lines.push(format!(
            "{rel} is replaced whole by an addon; the composed overlay starts from that archive's resources"
        ));
    }
    let mut changes: Vec<Change> = Vec::new();
    for op in erp_ops {
        let AssetOp::Erp(e) = &op.op else { continue };
        if skip == Some(op.origin.addon.as_str()) {
            continue;
        }
        let origin = op.origin.to_string();
        let resolve = |s: &swofty_addon::asset::Source| {
            Ok(s.resolve(&crate::build::source_dir(cx.store, &op.origin.addon, s.root))?)
        };
        let path = || match e {
            ErpOp::Overlay { source, .. } => resolve(source).ok(),
            _ => None,
        };
        let names = touched(e, written, screen_erps, &path);
        if names.is_empty() {
            continue;
        }
        match scratch.apply_for(e, &origin, &resolve) {
            Ok(()) => {
                for resource in names {
                    changes.push(Change {
                        resource,
                        who: (cx.name)(&op.origin.addon),
                        op: e,
                        addon: &op.origin.addon,
                    });
                }
                lines.push(format!(
                    "{} changes a resource the composer writes; the composed overlay is built on top of that change",
                    (cx.name)(&origin)
                ))
            }
            Err(err) => warnings.push(format!(
                "{}: its change to a HUD resource cannot be applied under {}'s composed HUD ({err}); the composed overlay replaces that resource with a copy of the game's own",
                (cx.name)(&origin),
                huds.join(", ")
            )),
        }
    }
    Ok(Layer {
        scratch,
        changes,
        lines,
        warnings,
    })
}

/// Composes `inputs` for a build: the archive changes in `erp_ops` that touch what the composer writes
/// are applied first to a scratch build, and the composer reads its resources from that. `template`
/// edits the template the composer starts from, and `screens` the game screens yield records hide
/// nodes of.
pub fn compose_in_build(
    cx: &Context,
    erp_ops: &[Op],
    inputs: &[Input],
    template: Option<TemplateBase>,
    screens: Option<ScreenBase>,
) -> Result<Composed> {
    let shared = screen_build::shared_scenes(cx.stock, inputs)?;
    let mut written: BTreeSet<&str> = dials::written().into_iter().collect();
    written.extend(inputs.iter().filter_map(|i| i.record.scene.as_deref()));
    written.extend(
        inputs
            .iter()
            .flat_map(|i| i.record.stock_nodes.iter())
            .filter(|s| !s.wrap.is_empty())
            .filter_map(|s| s.scene.as_deref()),
    );
    written.extend(shared.iter().map(String::as_str));
    written.extend(super::yields::written(inputs));
    let screen_written = screen_nodes::written(inputs);
    written.extend(screen_written.iter().map(String::as_str));
    let names: Vec<&str> = screen_written.iter().map(String::as_str).collect();
    let screen_erps: BTreeSet<String> = cx.stock.carriers(&names)?.into_values().flatten().collect();
    if inputs.iter().any(|i| i.record.screen.is_some()) {
        written.extend(screen_build::written());
    }
    let huds: Vec<String> = {
        let mut v: Vec<String> = inputs.iter().map(|i| (cx.name)(&i.addon)).collect();
        v.dedup();
        v.sort();
        v.dedup();
        v
    };
    let Layer {
        scratch,
        changes,
        mut lines,
        mut warnings,
    } = layer(cx, erp_ops, &written, &screen_erps, &huds, None)?;
    let layered = Layered {
        inner: cx.stock,
        build: &scratch,
    };
    let output = compose_with(&layered, inputs, template, screens, cx.packer).map_err(|e| match e {
        Error::HudConflict(c) if matches!(c.kind, Kind::Package { .. }) => {
            let Kind::Package { bytes, .. } = c.kind else {
                unreachable!()
            };
            let mut touching = conflict::addons_of(
                inputs.iter().map(|i| i.addon.as_str()).chain(
                    changes
                        .iter()
                        .filter(|ch| ch.resource == c.resource)
                        .map(|ch| ch.addon),
                ),
            );
            touching.retain(|a| !a.is_empty());
            let without = |addon: &str| -> Option<usize> {
                let l = layer(cx, erp_ops, &written, &screen_erps, &huds, Some(addon)).ok()?;
                let layered = Layered {
                    inner: cx.stock,
                    build: &l.scratch,
                };
                let rest: Vec<Input> = inputs.iter().filter(|i| i.addon != addon).cloned().collect();
                match compose_with(&layered, &rest, template, screens, cx.packer) {
                    Ok(_) if rest.is_empty() => layered
                        .read(dials::STOCK_ERP, &c.resource)
                        .ok()
                        .and_then(|f| f.first().map(Vec::len)),
                    Ok(o) => Some(o.template_bytes),
                    Err(Error::HudConflict(c)) => match c.kind {
                        Kind::Package { bytes, .. } => Some(bytes),
                        _ => None,
                    },
                    Err(_) => None,
                }
            };
            let sizes: Vec<(String, Option<usize>)> = touching
                .into_iter()
                .map(|a| {
                    let w = without(&a);
                    (a, w)
                })
                .collect();
            let parts = sizes
                .iter()
                .map(|(a, w)| (a.clone(), w.map_or(0, |w| bytes.saturating_sub(w))))
                .collect();
            let c = on_file(c, parts, &|a| {
                sizes
                    .iter()
                    .any(|(id, w)| id.as_str() == a && w.is_some_and(|w| w <= walk::PKG_LIMIT))
            });
            Error::Other(conflict_text(cx, &c, &changes))
        }
        Error::HudConflict(c) => Error::Other(conflict_text(cx, &c, &changes)),
        e => Error::Other(format!("the HUD elements do not compose: {e}")),
    })?;
    let left = super::check::uncovered(&layered, &output.archives)?;
    if !left.is_empty() {
        return Err(Error::Other(format!(
            "the composed HUD of {} would leave the game's own copy of a resource beside the composed one, and the game crashes loading the HUD when it mixes them: {}. Turn {} off in this profile and use Send Logs.",
            huds.join(", "),
            left.join("; "),
            huds.join(", ")
        )));
    }
    let rotations = super::check::constant_rotations(&output.archives)?;
    if !rotations.is_empty() {
        return Err(Error::Other(format!(
            "the composed HUD of {} has clips with a one-key rotation the game can read misaligned and crash on: {}",
            huds.join(", "),
            rotations.join("; ")
        )));
    }
    let unpadded = super::check::unpadded_clips(&output.archives)?;
    if !unpadded.is_empty() {
        return Err(Error::Other(format!(
            "the composed HUD of {} has clips whose key data the game can place misaligned and crash on: {}",
            huds.join(", "),
            unpadded.join("; ")
        )));
    }
    let owner = inputs.first().map(|i| i.addon.clone()).unwrap_or_default();
    let ops = output
        .ops("hud")
        .into_iter()
        .map(|op| Op {
            op: AssetOp::Erp(op),
            origin: Origin {
                addon: owner.clone(),
                item: Some(ORIGIN.into()),
            },
        })
        .collect();
    lines.extend(output.lines.iter().cloned());
    let editor = output.editor.as_ref().map(|e| {
        let towers = conflict::addons_of(
            changes
                .iter()
                .filter(|ch| [screens::STACKED, screens::CAP].contains(&ch.resource.as_str()))
                .map(|ch| ch.addon),
        );
        let e = e.clone().with_towers(&towers);
        let e = walk::EditorOver {
            off: turn_off(cx, &e.off),
            ..e
        };
        editor_text(cx.name, &e)
    });
    warnings.extend(editor.clone());
    Ok(Composed {
        output,
        ops,
        lines,
        warnings,
        editor,
    })
}

#[cfg(test)]
mod tests {
    use swofty_addon::asset::{Root, Source};

    use super::*;
    use crate::hud::GameStock;
    use crate::hud::conflict::{Kind, Setting};

    const HALO: &str = "nick.f1-2026-halo";
    const PLANKED: &str = "d.planked";
    const TOWER: &str = "pablo.tv-timing-tower";
    const S10: &str = "swofty.swofty-seasons-2010";
    const S11: &str = "swofty.swofty-seasons-2011";
    const S09: &str = "swofty.swofty-seasons-2009";
    const S90: &str = "swofty.f1-1990";
    const REQUIRED: [&str; 4] = [S09, S10, S11, S90];

    fn name(id: &str) -> String {
        match id {
            HALO => "Project Halo".into(),
            PLANKED => "Planked".into(),
            TOWER => "TV Timing Tower".into(),
            S10 => "SWOFTY 2010".into(),
            S11 => "SWOFTY 2011".into(),
            S09 => "SWOFTY 2009".into(),
            S90 => "F1 1990".into(),
            other => other.into(),
        }
    }

    #[test]
    fn a_composed_hud_of_several_addons_is_blamed_on_all_of_them() {
        let name = |origin: &str| origin.to_uppercase();
        let composed = format!("a.hud ({ORIGIN})");
        assert_eq!(blamed(&composed, &["a.hud", "a.hud"], &name), name(&composed));
        assert_eq!(
            blamed(&composed, &["b.hud", "a.hud"], &name),
            "the composed HUD of A.HUD, B.HUD"
        );
        assert_eq!(blamed("c.mod", &["b.hud", "a.hud"], &name), "C.MOD");
    }

    fn replace(path: &str) -> ErpOp {
        ErpOp::ReplaceResource {
            erp: screens::FLOW_RACE.into(),
            resource: dials::TEMPLATE.into(),
            fragment: 0,
            source: Source {
                root: Root::Addon,
                path: path.into(),
            },
        }
    }

    fn text(store: &Store, c: &Conflict, changes: &[Change]) -> String {
        let stock = GameStock::new(store.root.join("game"));
        let base = |rel: &str| store.root.join(rel);
        let packer = Packer::default();
        let cx = Context {
            store,
            packer: &packer,
            stock: &stock,
            base: &base,
            baseline: &base,
            puts: &[],
            name: &name,
            required: &|id| REQUIRED.contains(&id),
        };
        conflict_text(&cx, c, changes)
    }

    fn store(tag: &str) -> Store {
        let root = std::env::temp_dir().join(format!("swofty-hud-conflict-{tag}-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        Store::new(root)
    }

    #[test]
    fn a_preview_conflict_names_both_addons_and_what_to_turn_off() {
        let s = store("preview");
        let op = replace("uipre.bin");
        let changes = [Change {
            resource: screens::STACKED_UIPRE.into(),
            who: name(HALO),
            op: &op,
            addon: HALO,
        }];
        let c = Conflict {
            resource: screens::STACKED_UIPRE.into(),
            addons: vec![TOWER.into()],
            kind: Kind::Preview {
                element: "mask".into(),
                have: Setting::Visible(true),
                want: Setting::Visible(false),
            },
        };
        assert_eq!(
            text(&s, &c, &changes),
            "the HUD elements do not compose: Project Halo and TV Timing Tower set the HUD editor preview of the Track Position list differently: Project Halo shows mask, TV Timing Tower hides mask; turn Project Halo or TV Timing Tower off in this profile (driver_position_table_stacked.uipre from Project Halo)"
        );
        std::fs::remove_dir_all(&s.root).ok();
    }

    #[test]
    fn a_conflict_with_no_known_other_side_asks_for_logs() {
        let s = store("unknown");
        let c = Conflict {
            resource: screens::STACKED_UIPRE.into(),
            addons: vec![TOWER.into()],
            kind: Kind::Preview {
                element: "mask".into(),
                have: Setting::Visible(true),
                want: Setting::Visible(false),
            },
        };
        assert_eq!(
            text(&s, &c, &[]),
            "the HUD elements do not compose: another addon and TV Timing Tower set the HUD editor preview of the Track Position list differently: another addon shows mask, TV Timing Tower hides mask; turn TV Timing Tower off in this profile and use Send Logs (driver_position_table_stacked.uipre from another addon)"
        );
    }

    #[test]
    fn a_board_too_big_for_the_ui_tree_names_every_addon_on_it_and_which_to_turn_off() {
        let s = store("walk");
        let walk = |off: Vec<String>| Conflict {
            resource: screens::STACKED.into(),
            addons: vec![S10.into(), S11.into(), TOWER.into()],
            kind: Kind::Walk {
                screen: "standings".into(),
                board: 57_116,
                instances: 7,
                slots: 74_616,
                off,
            },
        };
        let all = walk(vec![S10.into(), S11.into(), TOWER.into()]);
        assert_eq!(
            text(&s, &all, &[]),
            "the HUD elements do not compose: SWOFTY 2010, SWOFTY 2011 and TV Timing Tower together make the Track Position list too big for the game: about 74616 of the 65536 slots one screen can hold, and the game can close as soon as it shows it; turn TV Timing Tower off in this profile (the board holds 7 host scenes, 57116 walk slots in all)"
        );
        let needed = walk(vec![S10.into(), S11.into()]);
        assert!(
            text(&s, &needed, &[]).contains("; turn SWOFTY 2010 or SWOFTY 2011 off in this profile ("),
            "{}",
            text(&s, &needed, &[])
        );
        let none = walk(vec![]);
        assert!(
            text(&s, &none, &[])
                .contains("; turn some of SWOFTY 2010, SWOFTY 2011 and TV Timing Tower off in this profile"),
            "{}",
            text(&s, &none, &[])
        );
    }

    fn file(parts: Vec<(&str, usize)>, bytes: usize, fits: &[&str]) -> Box<Conflict> {
        let c = Box::new(Conflict {
            resource: dials::TEMPLATE.into(),
            addons: Vec::new(),
            kind: Kind::Package {
                bytes,
                parts: Vec::new(),
                off: Vec::new(),
            },
        });
        let parts = parts.into_iter().map(|(a, n)| (a.to_owned(), n)).collect();
        on_file(c, parts, &|a| fits.contains(&a))
    }

    #[test]
    fn a_ui_file_past_what_the_game_addresses_names_every_addon_with_its_bytes_largest_first_and_offers_the_free_one()
     {
        let s = store("package");
        let stuck = file(
            vec![
                (S09, 1_078_280),
                (TOWER, 4_069_780),
                (S10, 810_000),
                (S11, 810_000),
            ],
            8_760_000,
            &[TOWER, S09, S10, S11],
        );
        assert_eq!(stuck.addons, [TOWER, S09, S10, S11]);
        assert_eq!(
            text(&s, &stuck, &[]),
            "the HUD elements do not compose: TV Timing Tower (4069780 bytes), SWOFTY 2009 (1078280 bytes), SWOFTY 2010 (810000 bytes) and SWOFTY 2011 (810000 bytes) together make the HUD's template file too big for the game: 8760000 bytes, and the game can address only 8388608 bytes of one UI file, so it stays on the health warning screen at start and never reaches the menu; turn TV Timing Tower off in this profile (hud_dynamic_templates.ui is made of every HUD add-on's templates)"
        );
    }

    #[test]
    fn an_addon_that_edits_the_template_is_named_and_offered() {
        let s = store("package-edit");
        let c = file(
            vec![
                (S09, 1_078_280),
                (HALO, 3_964_544),
                (S10, 810_000),
                (S11, 810_000),
            ],
            8_653_708,
            &[HALO, S09, S10, S11],
        );
        let t = text(&s, &c, &[]);
        assert!(
            t.contains("Project Halo (3964544 bytes), SWOFTY 2009 (1078280 bytes)"),
            "{t}"
        );
        assert!(t.contains("; turn Project Halo off in this profile ("), "{t}");
    }

    #[test]
    fn an_addon_another_addon_requires_is_named_but_not_offered() {
        let s = store("package-required");
        let c = file(
            vec![
                (S09, 1_078_280),
                (HALO, 3_964_544),
                (S10, 810_000),
                (S11, 810_000),
            ],
            8_653_708,
            &[S09, S10, S11, HALO],
        );
        let t = text(&s, &c, &[]);
        assert!(t.contains("SWOFTY 2009 (1078280 bytes)"), "{t}");
        assert!(t.contains("; turn Project Halo off in this profile ("), "{t}");
        assert!(!t.contains("turn SWOFTY"), "{t}");
        assert!(!t.contains("or SWOFTY"), "{t}");
    }

    #[test]
    fn when_no_single_removal_fits_the_refusal_says_so() {
        let s = store("package-none");
        let c = file(
            vec![(S09, 1_078_280), (HALO, 3_964_544), (TOWER, 4_069_780)],
            10_900_000,
            &[],
        );
        let t = text(&s, &c, &[]);
        assert!(
            t.contains("; no single addon brings it under the limit, so turn several of TV Timing Tower and Project Halo off in this profile ("),
            "{t}"
        );
    }

    #[test]
    fn a_walk_refusal_leaves_out_the_addons_another_enabled_addon_requires() {
        let s = store("walk-required");
        let c = Conflict {
            resource: screens::STACKED.into(),
            addons: vec![S10.into(), S11.into(), TOWER.into()],
            kind: Kind::Walk {
                screen: "standings".into(),
                board: 57_116,
                instances: 7,
                slots: 74_616,
                off: vec![S10.into(), S11.into(), TOWER.into()],
            },
        };
        let t = text(&s, &c, &[]);
        assert!(
            t.contains("SWOFTY 2010, SWOFTY 2011 and TV Timing Tower together make"),
            "{t}"
        );
        assert!(t.contains("; turn TV Timing Tower off in this profile ("), "{t}");
    }

    #[test]
    fn a_board_too_big_for_hud_customisation_warns_with_every_addon_on_it_and_which_to_turn_off() {
        let editor = |addons: Vec<&str>, off: Vec<&str>, hosts, records| walk::EditorOver {
            addons: addons.into_iter().map(String::from).collect(),
            off: off.into_iter().map(String::from).collect(),
            board: walk::Board {
                cap: 8,
                hosts,
                records,
                tower: 0,
            },
        };
        let five = editor(vec![S10, S11, TOWER], vec![S10, S11, TOWER], 29_000, 5);
        assert_eq!(
            editor_text(&name, &five),
            "SWOFTY 2010, SWOFTY 2011 and TV Timing Tower together make the Track Position list too big for HUD customisation (OSD Customization in the pause menu): about 77508 of the 65536 slots one screen can hold, and the game closes when it opens. Races show the list as before. Turn SWOFTY 2010, SWOFTY 2011 or TV Timing Tower off in this profile before you open HUD customisation (it holds the board, 6 host scenes of 29008 walk slots in all, beside about 48500 slots of the rest of the HUD)"
        );
        let one = editor(vec![TOWER], vec![TOWER], 21_900, 1);
        assert!(
            editor_text(&name, &one).starts_with(
                "TV Timing Tower makes the Track Position list too big for HUD customisation (OSD Customization in the pause menu): about 70408 of"
            ),
            "{}",
            editor_text(&name, &one)
        );
        let none = editor(vec![S10, TOWER], vec![], 30_000, 2);
        assert!(
            editor_text(&name, &none)
                .contains("Turn some of SWOFTY 2010 and TV Timing Tower off in this profile"),
            "{}",
            editor_text(&name, &none)
        );
    }

    #[test]
    fn a_full_anim_string_table_names_the_addon_whose_copy_filled_it() {
        let s = store("clips");
        let op = replace("dial.bin");
        let changes = [Change {
            resource: dials::F125.strtab.into(),
            who: name(HALO),
            op: &op,
            addon: HALO,
        }];
        let c = Conflict {
            resource: dials::F125.strtab.into(),
            addons: vec![S10.into()],
            kind: Kind::Clips {
                scene: dials::F125.scene.into(),
                last: "zz_~".into(),
            },
        };
        assert_eq!(
            text(&s, &c, &changes),
            "the HUD elements do not compose: Project Halo and SWOFTY 2010 both animate the dial, and Project Halo's animation names leave none after them for SWOFTY 2010; turn Project Halo or SWOFTY 2010 off in this profile (Project Halo's anim string table ends at zz_~)"
        );
    }

    #[test]
    fn lists_read_as_english() {
        let v = |a: &[&str]| a.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(and_list(&v(&["A"])), "A");
        assert_eq!(and_list(&v(&["A", "B", "C"])), "A, B and C");
        assert_eq!(or_list(&v(&["A", "B"])), "A or B");
    }
}
