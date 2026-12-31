use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

mod merges;
mod puts;
mod shaders;
mod warnings;

#[cfg(test)]
pub(super) use self::merges::kept_menus_line;
pub(super) use self::merges::{carries_handling, merged_later, slice_merges};
pub(super) use self::shaders::{Shaders, stamp as stamp_shaders};
#[cfg(test)]
pub(super) use self::warnings::stock_holders;
pub(super) use self::warnings::{
    missing_archives, stock_holders_cached, stray_asset_group_line, stray_asset_groups,
};

use self::merges::{contested_in, keep_menus, record_merge, ui_merge_notes};
use self::puts::{ArchivePut, after_puts, archive_puts};
use self::warnings::{duplicate_entry, incomplete_texture, missing_resource};
use super::failure::while_doing;
use super::inputs::Inputs;
use super::{Built, Pipeline, source_dir};
use crate::activation::ers::{self, ErsMap};
use crate::activation::handling;
use crate::activation::place::ai_file_of;
use crate::activation::ui::Kept;
use crate::asset::Kind;
use crate::asset::{AssetOp, Op, Source};
use crate::content::runtime_assets::{Prebuilt, overlay_fits};
use crate::erp::{ErpBuild, Held, Resized, reads};
use crate::manifest::relative_inside;
use crate::ops::ErpOp;
use crate::planner::Route;
use crate::{Error, Result};

/// What applying the archive changes leaves for placing the files.
pub(super) struct Archives {
    /// The `file.put` ops, which the file stage places.
    pub file_ops: Vec<Op>,
    /// The mip files the archive build writes, by the game path they go to.
    pub mipmaps: BTreeMap<String, PathBuf>,
    /// The archives put whole that later resource edits were built over.
    pub built_over: BTreeSet<String>,
    /// The shader archives imported mods put whole, completed with the game's resources they lack.
    pub shaders: Shaders,
}

type Puts = BTreeMap<String, ArchivePut>;

/// Where the archive build reads each archive from: the copy an earlier stage staged, else the one an
/// addon puts whole, else the one an added track places, else the game's own.
pub(in crate::games::f1_25::build) struct Bases<'s> {
    pub staged: BTreeMap<String, PathBuf>,
    pub puts: &'s Puts,
    pub added: BTreeMap<String, PathBuf>,
    pub original: &'s dyn Fn(&str) -> PathBuf,
}

impl Bases<'_> {
    pub(in crate::games::f1_25::build) fn path(&self, rel: &str) -> PathBuf {
        self.staged
            .get(rel)
            .or_else(|| self.puts.get(rel).map(|p| &p.path))
            .or_else(|| self.added.get(rel))
            .cloned()
            .unwrap_or_else(|| (self.original)(rel))
    }
}

/// What applying the ERP ops leaves for writing the archives: every origin that writes, in load order (the
/// later wins), and the overlay archives that load as they are.
#[derive(Default)]
struct Applied {
    ranks: Vec<String>,
    prebuilt: Vec<Prebuilt>,
}

impl Pipeline<'_, '_> {
    /// Applies every addon's ERP ops to the game's archives and the archives addons put whole, as runtime
    /// resources or as archives written to the overlay.
    pub(super) fn apply_archives(
        &mut self,
        inputs: &Inputs,
        ers_maps: &[ErsMap],
        menu_kept: &Kept,
    ) -> Result<Archives> {
        let run = self.run;
        let (file_ops, mut erp_ops, mut puts) = self.archive_ops()?;
        let shaders = shaders::complete(&mut self.built, run, &file_ops)?;
        for (rel, put) in &mut puts {
            if let Some(merged) = shaders.get(&rel.to_ascii_lowercase())
                && merged.origin == put.origin
            {
                put.path = merged.path.clone();
            }
        }
        let carried = {
            let put_paths: Vec<(&str, &Path)> = puts
                .iter()
                .map(|(rel, put)| (rel.as_str(), put.path.as_path()))
                .collect();
            handling::carried(
                &inputs.handling_maps,
                &put_paths,
                &self.built.plan.data,
                &|rel| run.original(rel),
                &|id| run.store.addon_dir(id),
            )
        };
        // A later resource edit makes the composed ERP the final file. The file stage then skips
        // the original put, so start composition from the season's handling, including its base car.
        if !inputs.handling_maps.is_empty() && !puts.is_empty() {
            let edited = puts::edited_archives(&erp_ops);
            let targets = handling::AddonTargets::new(&inputs.handling_maps, &|id| run.store.addon_dir(id));
            let packer = run.eager_packer();
            for (rel, put) in &mut puts {
                let group = targets.for_source(&put.path);
                if group.is_empty() || !relative_inside(rel) || !edited.contains(rel.as_str()) {
                    continue;
                }
                let out = self.built.overlay.join("handling-base").join(rel);
                if handling::edit_archive(&put.path, &group, &out, &mut self.built.lines, &packer)? > 0 {
                    put.path = out;
                }
            }
        }
        // Nor does the file stage give such a put the tracks' ERS settings, so compose over a copy that has them.
        if !ers_maps.is_empty() && !puts.is_empty() {
            let edited = puts::edited_archives(&erp_ops);
            let packer = run.eager_packer();
            let mut given = 0;
            for (rel, put) in &mut puts {
                if !ers::is_car_archive(rel) || !relative_inside(rel) || !edited.contains(rel.as_str()) {
                    continue;
                }
                let out = self.built.overlay.join("ers-base").join(rel);
                let n = ers::edit_archive(&put.path, ers_maps, &out, &packer)?;
                if n > 0 {
                    given += n;
                    put.path = out;
                }
            }
            if given > 0 {
                self.built.lines.push(format!(
                    "ers: {given} handling file(s) in car archives addons put and change get the tracks' settings"
                ));
            }
        }
        for (id, folder, n) in stray_asset_groups(&run.game.dir, &file_ops) {
            self.built
                .warnings
                .push(stray_asset_group_line(&run.origin_name(&id), &folder, n));
        }
        let original = |rel: &str| run.original(rel);
        let bases = Bases {
            staged: self.built.plan.data.clone(),
            puts: &puts,
            added: self.built.plan.added.clone(),
            original: &original,
        };
        if !inputs.hud_slots.is_empty() {
            let base = |rel: &str| bases.path(rel);
            let cache = |addon: &str| run.store.addon_cache_dir(addon);
            let (ops, lines) = crate::hud::slots::ops(&inputs.hud_slots, &base, &cache)?;
            self.built
                .lines
                .extend(lines.into_iter().map(|l| format!("hud slot: {l}")));
            erp_ops.splice(0..0, ops);
        }
        if !inputs.hud_inputs.is_empty() {
            let ops = crate::diagnostics::phases::time_part("build.apply.hud", || {
                self.compose_hud(inputs, &bases, &erp_ops)
            })?;
            erp_ops.extend(ops);
        }
        let mut archives = Archives {
            file_ops,
            mipmaps: BTreeMap::new(),
            built_over: BTreeSet::new(),
            shaders,
        };
        if erp_ops.is_empty() && puts.is_empty() {
            return Ok(archives);
        }
        self.drop_unreadable(&mut erp_ops, &bases);
        self.note_built_over_puts(&erp_ops, &puts);
        let base = |rel: &str| bases.path(rel);
        let resolve = |rel: &str| run.original(rel);
        let mut erps = ErpBuild::new(&base)
            .with_baseline(&resolve)
            .with_packer(self.run.packer.clone());
        for rel in puts.keys() {
            erps.load(rel)?;
        }
        for (erp, resource) in menu_kept.keys() {
            erps.keep(erp, resource);
        }
        let applied = crate::diagnostics::phases::time_part("build.apply.ops", || {
            self.apply_erp_ops(&mut erps, &erp_ops, &puts, &base)
        })?;
        crate::diagnostics::phases::time_part("build.apply.checks", || {
            self.check_archives(
                &mut erps,
                &erp_ops,
                inputs,
                ers_maps,
                menu_kept,
                &applied.prebuilt,
                &puts,
                &carried,
            )
        })?;
        archives.mipmaps = erps.take_mipmaps();
        let resized = crate::diagnostics::phases::time_part("build.apply.write", || {
            self.write_archives(erps, &bases.staged, applied)
        })?;
        self.built.warnings.extend(crate::diagnostics::phases::time_part(
            "build.apply.stock_holders",
            || {
                stock_holders_cached(
                    &run.game.dir,
                    &resized,
                    &run.store.root.join("cache").join(crate::cache::STOCK_HOLDERS_DIR),
                )
            },
        ));
        archives.built_over = self.built_over(&puts, &bases.staged);
        Ok(archives)
    }

    /// The planner's file and ERP ops, and the archives addons put whole; the ERP ops an archive put
    /// replaces are dropped.
    fn archive_ops(&mut self) -> Result<(Vec<Op>, Vec<Op>, Puts)> {
        let run = self.run;
        let planner = &mut self.planner;
        let file_ops = planner.take_files();
        let mut erp_ops = planner.take_erp();
        let puts = archive_puts(run.store, &file_ops, &erp_ops, &|o| run.rank(o))?;
        for (rel, put) in &puts {
            planner.put_archive(rel, &put.origin);
        }
        erp_ops.retain_mut(|op| {
            let rank = run.rank(&op.origin);
            after_puts(op, &puts, rank)
        });
        Ok((file_ops, erp_ops, puts))
    }

    /// Composes the HUD addons' layers into the game's HUD, and the ERP ops that put it in.
    fn compose_hud(&mut self, inputs: &Inputs, bases: &Bases, erp_ops: &[Op]) -> Result<Vec<Op>> {
        let run = self.run;
        let (store, game) = (run.store, run.game);
        let packer = self.run.eager_packer();
        let Self { built, session, .. } = self;
        let (hud_inputs, shared) = crate::hud::shared_records(inputs.hud_inputs.clone())?;
        built.lines.extend(shared.iter().map(|l| format!("hud: {l}")));
        let hud_inputs = &hud_inputs;
        let mut stock = crate::hud::GameStock::with_baseline(&game.dir, &store.root)
            .unwrap_or_else(|_| crate::hud::GameStock::new(&game.dir));
        if let Some(depots) = crate::game_folder::stock::Depots::of_folder(&game.dir) {
            let mut added = crate::game_folder::placed::Placed::load(&store.root)?.added();
            added.extend(bases.puts.keys().chain(bases.added.keys()).cloned());
            stock = stock.with_file_list(depots, added);
        }
        let base = |rel: &str| bases.path(rel);
        let resolve = |rel: &str| run.original(rel);
        let name = |origin: &str| run.origin_name(origin);
        let required = |id: &str| {
            run.order
                .iter()
                .filter_map(|o| run.addons.get(o))
                .any(|m| m.id != id && m.requires.iter().any(|r| r.id == id))
        };
        let (mfd_rows, page_rows) = match inputs.menus {
            true => (crate::ui::mfd_rows(session), crate::ui::page_rows(session)),
            false => (Vec::new(), Vec::new()),
        };
        let pit = inputs.menus && crate::ui::pit_info_on(session);
        let page = crate::ui::mfd_page_rows(&mfd_rows);
        let mfd_edit = |data: &[u8]| crate::ui::mfd_templates(data, &page, &page_rows, pit);
        let gate = |data: &[u8]| crate::ui::patch::persistent_gate(data);
        let menus = inputs.menus;
        let screen_edit = |res: &str| {
            (menus && res == crate::ui::PERSISTENT_UI).then_some(&gate as crate::hud::TemplateBase)
        };
        let put_names: Vec<String> = bases.puts.keys().cloned().collect();
        let composed = crate::hud::integrate::compose_in_build(
            &crate::hud::integrate::Context {
                store,
                stock: &stock,
                base: &base,
                baseline: &resolve,
                puts: &put_names,
                name: &name,
                required: &required,
                packer: &packer,
            },
            erp_ops,
            hud_inputs,
            (!page.is_empty() || !page_rows.is_empty() || pit)
                .then_some(&mfd_edit as crate::hud::TemplateBase),
            Some(&screen_edit),
        )?;
        let owner = hud_inputs[0].addon.clone();
        composed
            .output
            .write(&store.addon_cache_dir(&owner).join("hud"))?;
        built
            .lines
            .extend(composed.lines.iter().map(|l| format!("hud: {l}")));
        built.lines.extend(crate::game_folder::stock::extra_lines(
            &stock.extra_archives(),
            "hud: ",
            " is not one of the game's files and no add-on placed it; left as it is",
        ));
        built.warnings.extend(composed.warnings);
        built.report.hud_editor = composed.editor;
        Ok(composed.ops)
    }

    /// Drops the ERP ops that read an archive neither the game folder, an addon's put nor an added track has,
    /// with a warning for each addon.
    fn drop_unreadable(&mut self, erp_ops: &mut Vec<Op>, bases: &Bases) {
        let run = self.run;
        let mut absent: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        erp_ops.retain(|op| {
            let AssetOp::Erp(e) = &op.op else {
                return true;
            };
            let gone: Vec<&str> = reads(e)
                .into_iter()
                .filter(|rel| relative_inside(rel) && !bases.path(rel).is_file())
                .collect();
            if gone.is_empty() {
                return true;
            }
            absent
                .entry(op.origin.addon.clone())
                .or_default()
                .extend(gone.into_iter().map(str::to_owned));
            false
        });
        for (id, rels) in &absent {
            self.built
                .warnings
                .push(missing_archives(&run.origin_name(id), rels));
        }
    }

    fn note_built_over_puts(&mut self, erp_ops: &[Op], puts: &Puts) {
        if puts.is_empty() {
            return;
        }
        // HUD composition and unreadable inputs can change the targets since handling.
        let edited = puts::edited_archives(erp_ops);
        for (rel, put) in puts {
            if edited.contains(rel.as_str()) {
                self.built.lines.push(format!(
                    "erp: {rel}: later changes apply to the whole archive {} puts",
                    put.origin
                ));
            }
        }
    }

    /// Applies each ERP op in load order. On the runtime route an overlay archive that fits loads as it is;
    /// any other goes in resource by resource.
    fn apply_erp_ops(
        &mut self,
        erps: &mut ErpBuild,
        erp_ops: &[Op],
        puts: &Puts,
        base: &dyn Fn(&str) -> PathBuf,
    ) -> Result<Applied> {
        let run = self.run;
        let store = run.store;
        let name = |origin: &str| run.origin_name(origin);
        let Self { planner, built, .. } = self;
        let contested =
            crate::erp::contested_ui(erp_ops, &|op, s| source_dir(store, &op.origin.addon, s.root));
        let runtime_route = planner.route(Kind::Erp) == Route::Runtime;
        let mut applied = Applied::default();
        let slices = slice_merges(erp_ops);
        for (at, op) in erp_ops.iter().enumerate() {
            run.cancel()?;
            crate::now_doing(format!("applying {}", op.origin));
            let id = &op.origin.addon;
            let resolve = |s: &Source| Ok(s.resolve(&source_dir(store, id, s.root))?);
            let origin = op.origin.to_string();
            if matches!(op.op, AssetOp::Erp(_)) && !applied.ranks.contains(&origin) {
                applied.ranks.push(origin.clone());
            }
            match &op.op {
                AssetOp::Erp(ErpOp::Overlay {
                    erps: targets,
                    source,
                }) if runtime_route => {
                    let path = resolve(source)?;
                    match overlay_loads_whole(erps, &path, at, targets, &slices, &contested, base)? {
                        Ok(resources) => applied.prebuilt.push(Prebuilt {
                            origin,
                            path,
                            erps: targets.clone(),
                            resources,
                        }),
                        Err(why) => {
                            built.lines.push(format!(
                                "erp: {origin}: its overlay archive goes in resource by resource; {why}"
                            ));
                            erps.apply_for(
                                &ErpOp::Overlay {
                                    erps: targets.clone(),
                                    source: source.clone(),
                                },
                                &origin,
                                &resolve,
                            )
                            .map_err(|e| while_doing(format_args!("applying {}", op.origin), e))?;
                            ui_merge_notes(built, planner, erps.take_ui_merges(), &name);
                        }
                    }
                }
                AssetOp::Erp(erp) => {
                    erps.set_merge_ui(op.origin.item.as_deref() != Some(crate::hud::integrate::ORIGIN));
                    match erps.apply_for(erp, &op.origin.to_string(), &resolve) {
                        Ok(()) => {}
                        Err(Error::ResourceMissing { erp, resource }) if puts.contains_key(&erp) => {
                            built.warnings.push(missing_resource(
                                &name(&op.origin.to_string()),
                                &erp,
                                &resource,
                                &name(&puts[&erp].origin.to_string()),
                            ));
                            continue;
                        }
                        Err(Error::DuplicateEntry {
                            resource,
                            at,
                            entry,
                            earlier,
                        }) => {
                            return Err(Error::Other(duplicate_entry(
                                &name(&op.origin.to_string()),
                                &name(&earlier),
                                &format!("{}", op.origin),
                                &format!("{resource}: {at}"),
                                &entry,
                            )));
                        }
                        Err(Error::StaleInput { rel, detail }) => {
                            return Err(Error::StaleInput {
                                rel,
                                detail: format!("applying {}: {detail}", op.origin),
                            });
                        }
                        Err(e) => return Err(while_doing(format_args!("applying {}", op.origin), e)),
                    }
                    for m in erps.take_merges() {
                        record_merge(built, planner, &op.origin, m);
                    }
                    ui_merge_notes(built, planner, erps.take_ui_merges(), &name);
                }
                AssetOp::Warn { message } => built.warnings.push(format!("{}: {message}", op.origin)),
                _ => {}
            }
        }
        Ok(applied)
    }

    /// The checks and repairs over the archives as the ops left them: wheel positions, the handling changes
    /// and the tracks' ERS settings in other addons' handling files, the track menus kept, UI rules, texture
    /// arrays and textures, and stale size headers, which fail the build when they cannot be fixed.
    #[allow(clippy::too_many_arguments)]
    fn check_archives(
        &mut self,
        erps: &mut ErpBuild,
        erp_ops: &[Op],
        inputs: &Inputs,
        ers_maps: &[ErsMap],
        menu_kept: &Kept,
        prebuilt: &[Prebuilt],
        puts: &Puts,
        carried: &BTreeMap<String, handling::Carried>,
    ) -> Result<()> {
        let run = self.run;
        let name = |origin: &str| run.origin_name(origin);
        let packer = self.run.packer.clone();
        let ui_checks = run.store.root.join("cache").join(crate::cache::UI_CHECKS_DIR);
        let Self { planner, built, .. } = self;
        built.warnings.extend(crate::diagnostics::phases::time_part(
            "build.check.wheels",
            || erps.wheel_warnings(),
        ));
        let later = |a: &str, b: &str| {
            let at = |id: &str| run.order.iter().position(|o| o == id).unwrap_or(usize::MAX);
            at(a) > at(b)
        };
        handling::reapply(
            erps,
            carried,
            &later,
            &name,
            &mut built.lines,
            &mut built.warnings,
            &packer,
        )?;
        if !ers_maps.is_empty() {
            let car = |rel: &str| ers::in_teams(rel) || (puts.contains_key(rel) && ers::is_car_archive(rel));
            let edited = erps.edit_written(|rel, r| match car(rel) && r.kind() == "VTF" {
                true => ers::edit_vtf(r, ers_maps, &packer),
                false => Ok(None),
            })?;
            if edited > 0 {
                built.lines.push(format!(
                    "ers: {edited} handling file(s) other addons change get the tracks' settings too"
                ));
            }
        }
        let keeper = |h: &Held| {
            let codes = menu_kept.get(&(h.erp.clone(), h.resource.clone()))?;
            inputs
                .tracks
                .kept
                .iter()
                .filter(|(_, p, _)| codes.contains(&p.track_code))
                .map(|(_, _, o)| o)
                .max_by_key(|o| run.rank(o))
                .cloned()
        };
        let origin = |s: &str| {
            erp_ops
                .iter()
                .find(|op| op.origin.to_string() == s)
                .map(|op| op.origin.clone())
        };
        keep_menus(built, planner, erps.take_held(), &keeper, &origin, &name);
        for n in erps.take_notes() {
            built.lines.push(format!("erp: {n}"));
        }
        let huds: Vec<&str> = inputs.hud_inputs.iter().map(|i| i.addon.as_str()).collect();
        let blamed = |origin: &str| crate::hud::integrate::blamed(origin, &huds, &name);
        for w in crate::diagnostics::phases::time_part("build.check.ui", || {
            erps.check_ui(&blamed, Some(&ui_checks))
        })? {
            built.warnings.push(format!("ui: {w}"));
        }
        for line in crate::diagnostics::phases::time_part("build.check.arrays", || erps.cohere_arrays())? {
            built.lines.push(format!("erp: {line}"));
        }
        let left_out = erps.drop_short_textures()?;
        for left in &left_out {
            let instead = match &left.instead {
                Some(origin) => Some(name(origin)),
                None => match prebuilt_with(prebuilt, &left.erp, &left.resource)? {
                    Some(origin) => Some(name(origin)),
                    None => puts.get(&left.erp).map(|p| name(&p.origin.to_string())),
                },
            };
            built
                .warnings
                .push(incomplete_texture(&name(&left.origin), left, instead.as_deref()));
        }
        crate::content::texture_scan::save_built(
            &built.overlay,
            &left_out,
            &|id| run.name(id),
            erps.short_written(),
        );
        for (severity, w) in
            crate::diagnostics::phases::time_part("build.check.textures", || erps.check_textures(&blamed))
        {
            let kind = match severity {
                crate::content::texture_check::Severity::Invalid => "texture the game's renderer may reject",
                _ => "texture",
            };
            built.warnings.push(format!("{kind}: {w}"));
        }
        let stats = crate::diagnostics::phases::time_part("build.check.stats", || erps.repair_stats());
        if let Some((origin, files)) = by_origin(&stats.broken).first() {
            let who = name(origin);
            let fix = format!("Turn {who} off in this profile.");
            return Err(Error::Other(crate::erp::unrepairable_message(&who, files, &fix)));
        }
        for (origin, files) in by_origin(&stats.repaired) {
            built.lines.push(format!(
                "erp: {}",
                crate::erp::repaired_note(&name(&origin), &files)
            ));
        }
        Ok(())
    }

    /// Writes the changed archives. On the runtime route only those the in-game loader can't patch are
    /// built into the game files and the rest become runtime resources; else every changed archive is
    /// written, linked from the cache where an earlier build wrote it the same. The archives whose changes
    /// alter a stock layout.
    fn write_archives(
        &mut self,
        mut erps: ErpBuild,
        staged: &BTreeMap<String, PathBuf>,
        applied: Applied,
    ) -> Result<Vec<Resized>> {
        let run = self.run;
        let Self {
            planner,
            runtime,
            built,
            split_later,
            ..
        } = self;
        if let Some(note) = planner.route_note(Kind::Erp) {
            built.lines.push(format!("erp: {note}"));
        }
        let archives = run.store.root.join("cache").join(crate::cache::ARCHIVES_DIR);
        if planner.route(Kind::Erp) != Route::Runtime {
            let resized = erps.resized();
            let (written, linked) = erps.write_cached(&built.overlay, Some(&archives), &|| run.cancel())?;
            if !linked.is_empty() {
                built.lines.push(format!(
                    "erp: {} of {} archive(s) unchanged since an earlier build, linked from the cache",
                    linked.len(),
                    written.len()
                ));
            }
            built.linked = linked;
            stage_erps(built, staged, written)?;
            return Ok(resized);
        }
        let crate::erp::BuiltIn {
            outside,
            resized,
            linked,
        } = erps.take_built_in(&built.overlay, Some(&archives), &|| run.cancel())?;
        for rel in &outside {
            built.lines.push(format!(
                "erp: {rel} built into the game files; the in-game loader patches only archives under 2025_asset_groups"
            ));
        }
        for r in &resized {
            let (uri, why) = &r.resources[0];
            built.lines.push(format!(
                "erp: {} built into the game files; {} resource(s) in it cannot be loaded in game, such as {uri}: {why}",
                r.erp,
                r.resources.len()
            ));
        }
        let built_in: Vec<String> = resized.iter().map(|r| r.erp.clone()).chain(outside).collect();
        if !linked.is_empty() {
            built.lines.push(format!(
                "erp: {} of the {} archive(s) built into the game files unchanged since an earlier build, linked from the cache",
                linked.len(),
                built_in.len()
            ));
        }
        built.linked = linked;
        let Applied { ranks, mut prebuilt } = applied;
        for p in &mut prebuilt {
            let teams: Vec<String> = split_later
                .iter()
                .filter(|t| p.erps.contains(&t.main))
                .flat_map(|t| t.files.values().cloned())
                .collect();
            p.erps.extend(teams);
        }
        if !prebuilt.is_empty() {
            built.lines.push(format!(
                "erp: {} ready overlay archive(s) load as they are",
                prebuilt.len()
            ));
        }
        crate::now_doing("collecting the runtime resources");
        let resources = erps.resources().map(|(erp, resource, stock, origin)| {
            let team = split_later
                .iter()
                .find(|t| t.main == erp)
                .and_then(|t| ai_file_of(&t.code, &t.files, &resource.name));
            (team.unwrap_or(erp), resource, stock, origin)
        });
        let notes = runtime.resources(resources, &ranks, &prebuilt, &built.overlay)?;
        built.warnings.extend(notes);
        stage_erps(built, staged, built_in)?;
        Ok(resized)
    }

    /// The archives addons put whole that the build wrote over with later changes.
    fn built_over(&self, puts: &Puts, staged: &BTreeMap<String, PathBuf>) -> BTreeSet<String> {
        let in_plan: BTreeSet<String> = self
            .built
            .plan
            .data
            .keys()
            .map(|r| r.to_ascii_lowercase())
            .collect();
        let staged_l: BTreeSet<String> = staged.keys().map(|r| r.to_ascii_lowercase()).collect();
        puts.keys()
            .filter(|rel| {
                let l = rel.to_ascii_lowercase();
                in_plan.contains(&l) && !staged_l.contains(&l)
            })
            .cloned()
            .collect()
    }
}

/// Whether an overlay archive loads as it is on the runtime route: its resource count, or why it goes in
/// resource by resource.
pub(super) fn overlay_loads_whole(
    erps: &ErpBuild,
    path: &Path,
    at: usize,
    targets: &[String],
    slices: &[(usize, &str, &str)],
    contested: &BTreeSet<(String, String)>,
    base: &dyn Fn(&str) -> PathBuf,
) -> Result<std::result::Result<usize, String>> {
    let file = swofty_formats::erp::ErpFile::open(path)?;
    let stale = crate::erp::stale_stats_in(&file)?.len();
    let menus = file
        .erp
        .resources
        .iter()
        .any(|r| targets.iter().any(|t| erps.keeps(t, &r.name)));
    Ok(match merged_later(slices, at, targets, path)? {
        Some(why) => Err(why),
        None if let Some(wrong) = &file.wrong_length => Err(format!(
            "the in-game loader can't read {} for {} as it is: its index states {} bytes for {}, which takes {}",
            path.file_name().unwrap_or_default().display(),
            targets.join(", "),
            wrong.stated,
            wrong.entry,
            wrong.real
        )),
        None if menus => Err("it carries the track menu pictures".to_owned()),
        None if holds_unfit(&file, path)? => Err("it holds an incomplete texture".to_owned()),
        None if targets.iter().any(|t| !crate::erp::served_at_runtime(t)) => {
            Err("the in-game loader patches only archives under 2025_asset_groups".to_owned())
        }
        None if stale > 0 => Err(format!("{stale} resource(s) in it need their size headers fixed")),
        None if carries_handling(path, targets)? => {
            Err("it carries car handling files, which the game reads from the game file".to_owned())
        }
        None if let Some(uri) = contested_in(contested, path, targets)? => Err(format!(
            "another addon replaces {uri} whole too, and the two are merged node by node"
        )),
        None if file.erp.resources.iter().any(crate::erp::is_programme) => {
            Err("it carries a practice programme, which the game reads from the game file".to_owned())
        }
        None => overlay_fits(path, targets, base)?,
    })
}

/// The origin of the highest ready overlay archive that has `resource` for `erp`: the game reads it where the
/// build writes none of its own.
fn prebuilt_with<'a>(prebuilt: &'a [Prebuilt], erp: &str, resource: &str) -> Result<Option<&'a str>> {
    for p in prebuilt.iter().rev().filter(|p| p.erps.iter().any(|e| e == erp)) {
        if crate::erp::overlay_names(&p.path)?.iter().any(|n| n == resource) {
            return Ok(Some(&p.origin));
        }
    }
    Ok(None)
}

fn holds_unfit(file: &swofty_formats::erp::ErpFile, path: &Path) -> Result<bool> {
    let mut data = std::fs::File::open(path).map_err(crate::io_err(path))?;
    for r in file.erp.resources.iter().filter(|r| r.kind() == "GfxSurfaceRes") {
        let Some(pixels) = r.fragments.get(1) else {
            continue;
        };
        let head = file.fragment_data(&mut data, r, 0)?;
        if crate::content::texture_check::unfit(&head, pixels.size).is_some() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The resources in `list`, grouped by the origin that wrote them, in the order the origins first come.
fn by_origin(list: &[(String, String)]) -> Vec<(String, Vec<String>)> {
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    for (origin, r) in list {
        match out.iter_mut().find(|(o, _)| o == origin) {
            Some((_, rs)) => rs.push(r.clone()),
            None => out.push((origin.clone(), vec![r.clone()])),
        }
    }
    out
}

/// Puts the written archives in the plan: over the archive an added track places, else as the game file
/// they replace.
pub(in crate::games::f1_25::build) fn stage_erps(
    built: &mut Built,
    staged: &BTreeMap<String, PathBuf>,
    rels: Vec<String>,
) -> Result<()> {
    for rel in rels {
        let src = built.overlay.join(&rel);
        if let Some(placed) = built.plan.added.get_mut(&rel) {
            *placed = src;
            continue;
        }
        if built.plan.data.insert(rel.clone(), src).is_some() && !staged.contains_key(&rel) {
            return Err(Error::Other(format!("{rel} is replaced twice")));
        }
    }
    Ok(())
}
