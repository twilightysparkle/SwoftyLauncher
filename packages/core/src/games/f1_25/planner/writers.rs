use std::collections::{BTreeMap, BTreeSet};

pub use crate::asset::Kind;
use crate::asset::{AssetOp, FileKind, FileOp, GroupOp, Op, OpFile, Origin};
use crate::ops::{DbOps, ErpOp, PkgEdit};
use crate::profile::conflicts::Changes;

use super::{Conflict, Planner, Route, Target, Touched, target};

/// Which origins write each target of a build, and the load order.
#[derive(Clone, Copy)]
pub struct WhoWrites<'a> {
    writers: &'a BTreeMap<Target, Vec<Origin>>,
    ranks: &'a [Origin],
}

impl<'a> WhoWrites<'a> {
    /// The origin that writes any of `targets` last in load order.
    pub fn last_writer(&self, targets: &[Target]) -> Option<&'a Origin> {
        let rank = |o: &Origin| self.ranks.iter().position(|r| r == o);
        targets
            .iter()
            .filter_map(|t| self.writers.get(t))
            .flatten()
            .max_by_key(|o| rank(o))
    }
}

impl<'a> Planner<'a> {
    pub fn push(&mut self, op: Op) {
        self.rank(&op.origin);
        self.record(&op);
        if matches!(op.op, AssetOp::Erp(ErpOp::RemoveResource { .. })) {
            self.removals += 1;
        }
        if matches!(op.op, AssetOp::Track(_)) {
            self.tracks.push(op);
            return;
        }
        if matches!(op.op, AssetOp::Item(_)) {
            self.items.push(op);
            return;
        }
        let Some(kind) = op.op.kind() else {
            self.erp.push(op);
            return;
        };
        match self.route(kind) {
            Route::Runtime if !matches!(kind, Kind::Db | Kind::Erp) => self.planned.runtime.push(op),
            Route::Waiting => self.planned.waiting.push(op),
            Route::Build | Route::Runtime => match op.op {
                AssetOp::Db(db) => match self.db.last_mut() {
                    Some((origin, ops)) if *origin == op.origin => ops.ops.push(db),
                    _ => self.db.push((
                        op.origin,
                        DbOps {
                            schema_version: 1,
                            fields: BTreeMap::new(),
                            strict: false,
                            side_data: Default::default(),
                            ops: vec![db],
                        },
                    )),
                },
                AssetOp::Erp(_) => self.erp.push(op),
                _ => self.files.push(op),
            },
        }
    }

    fn record(&mut self, op: &Op) {
        let placed: Vec<String> = match (&op.op, self.mipmaps) {
            (AssetOp::Erp(ErpOp::AddMipmaps { source, target }), Some(names)) => names(&op.origin, source)
                .iter()
                .map(|rel| crate::erp::mipmap_path(target, rel))
                .collect(),
            _ => Vec::new(),
        };
        if placed.is_empty()
            && let Some((target, replaces)) = target(&op.op)
        {
            self.write(target, &op.origin, replaces);
        }
        for path in placed {
            self.write(Target::File(path), &op.origin, true);
        }
        if let (AssetOp::Erp(ErpOp::Overlay { erps, source }), Some(names)) = (&op.op, self.overlays) {
            for uri in names(&op.origin, source) {
                for erp in erps {
                    let target = Target::Resource {
                        erp: erp.clone(),
                        uri: uri.clone(),
                    };
                    self.write(target, &op.origin, true);
                }
            }
        }
    }

    pub fn push_file(&mut self, origin: &Origin, kind: FileKind, file: OpFile) {
        let db = file.ops.iter().any(|op| matches!(op, AssetOp::Db(_)));
        if kind == FileKind::Database || db {
            let ops = DbOps {
                schema_version: file.schema_version,
                fields: file.fields,
                strict: file.strict,
                side_data: file.side_data,
                ops: Vec::new(),
            };
            self.db.push((origin.clone(), ops));
        }
        for op in file.ops {
            self.push(Op {
                op,
                origin: origin.clone(),
            });
        }
    }

    pub fn add_fields(&mut self, addon: &str, fields: BTreeMap<String, Vec<String>>) {
        if !fields.is_empty() {
            self.fields.entry(addon.to_owned()).or_default().extend(fields);
        }
    }

    pub(super) fn rank(&mut self, origin: &Origin) -> usize {
        if self.ranks.last() == Some(origin) {
            return self.ranks.len() - 1;
        }
        match self.ranks.iter().position(|o| o == origin) {
            Some(at) => at,
            None => {
                self.ranks.push(origin.clone());
                self.ranks.len() - 1
            }
        }
    }

    pub(super) fn overrides(&mut self, target: &Target, winner: &Origin, lost: Vec<Origin>) {
        if lost.is_empty() {
            return;
        }
        let conflicts = &mut self.planned.conflicts;
        match conflicts.iter_mut().find(|c| c.target == *target) {
            Some(c) => {
                let before = std::mem::replace(&mut c.winner, winner.clone());
                for o in std::iter::once(before).chain(lost) {
                    if o != *winner && !c.overridden.contains(&o) {
                        c.overridden.push(o);
                    }
                }
                c.overridden.retain(|o| o != winner);
            }
            None => conflicts.push(Conflict {
                target: target.clone(),
                winner: winner.clone(),
                overridden: lost,
            }),
        }
    }

    // Splits the other writers of `target` into those before `origin` in load
    // order, which it overrides and which leave the list, and the latest after it.
    fn split(
        &mut self,
        target: &Target,
        origin: &Origin,
        keep_earlier: bool,
    ) -> (Vec<Origin>, Option<Origin>) {
        let mine = self.rank(origin);
        let ws = self.writers.get(target).cloned().unwrap_or_default();
        let (mut earlier, mut later, mut kept) = (Vec::new(), None, Vec::new());
        for w in ws {
            let rank = self.rank(&w);
            if w == *origin || rank > mine {
                if rank > mine && later.as_ref().is_none_or(|(r, _)| rank > *r) {
                    later = Some((rank, w.clone()));
                }
                kept.push(w);
            } else {
                if keep_earlier {
                    kept.push(w.clone());
                }
                earlier.push(w);
            }
        }
        if let Some(ws) = self.writers.get_mut(target) {
            *ws = kept;
        }
        (earlier, later.map(|(_, w)| w))
    }

    // A whole-resource write overrides the earlier slice writes into that
    // resource, and a slice write overrides the earlier whole-resource writes on
    // that slice, while a later write of either kind overrides it.
    fn across(&mut self, target: &Target, origin: &Origin) -> Vec<Origin> {
        let others: Vec<Target> = match target {
            Target::Slice { erp, uri, .. } => vec![Target::Resource {
                erp: erp.clone(),
                uri: uri.clone(),
            }],
            Target::Resource { erp, uri } => {
                let slice = |slice| Target::Slice {
                    erp: erp.clone(),
                    uri: uri.clone(),
                    slice,
                };
                self.writers
                    .range(slice(0)..=slice(usize::MAX))
                    .map(|(t, _)| t.clone())
                    .collect()
            }
            _ => return Vec::new(),
        };
        let mut lost = Vec::new();
        for other in others {
            let whole = matches!(other, Target::Resource { .. });
            let (earlier, later) = self.split(&other, origin, whole);
            if let Some(winner) = later {
                self.overrides(&other, &winner, vec![origin.clone()]);
            }
            lost.extend(earlier);
        }
        lost
    }

    pub(super) fn write(&mut self, target: Target, origin: &Origin, replaces: bool) {
        if !self.touched.contains_key(&origin.addon) {
            self.touched.insert(origin.addon.clone(), Touched::default());
        }
        let touched = self.touched.get_mut(&origin.addon).expect("inserted above");
        match target {
            Target::Record(key) => touched.records.insert(key),
            Target::Group(_) => false,
            _ => touched.other.insert(target.clone()),
        };
        if replaces {
            let (mut lost, later) = self.split(&target, origin, false);
            for w in self.across(&target, origin) {
                if !lost.contains(&w) {
                    lost.push(w);
                }
            }
            match later {
                Some(winner) => {
                    lost.push(origin.clone());
                    self.overrides(&target, &winner, lost);
                }
                None => self.overrides(&target, origin, lost),
            }
        }
        let writers = self.writers.entry(target).or_default();
        if !writers.contains(origin) {
            writers.push(origin.clone());
        }
    }

    /// What each addon writes so far: distinct records, resources, files and strings.
    pub fn changes(&self) -> BTreeMap<String, Changes> {
        self.touched
            .iter()
            .map(|(addon, t)| {
                let mut c = Changes {
                    database: t.records.len(),
                    ..Changes::default()
                };
                for target in &t.other {
                    c.count(target);
                }
                (addon.clone(), c)
            })
            .collect()
    }

    /// Records that `origin` replaced `target` (a merged texture-array slice, say).
    pub fn replaced(&mut self, target: Target, origin: &Origin) {
        self.write(target, origin, true);
    }

    /// Records that the writers of `target` were merged: none of them overrides another there.
    pub fn merged(&mut self, target: &Target) {
        self.planned.conflicts.retain(|c| c.target != *target);
    }

    /// Records that `keeper` keeps `target`, which `lost` replaces later in load order.
    pub fn kept(&mut self, target: Target, keeper: &Origin, lost: &Origin) {
        let writers = self.writers.entry(target.clone()).or_default();
        writers.retain(|w| w != lost);
        if !writers.contains(keeper) {
            writers.push(keeper.clone());
        }
        self.overrides(&target, keeper, vec![lost.clone()]);
    }

    /// Records that `origin` puts the whole archive `erp` with a `file.put`: it
    /// writes every resource other ops write in it, and load order decides.
    pub fn put_archive(&mut self, erp: &str, origin: &Origin) {
        let inside: Vec<Target> = self
            .writers
            .keys()
            .filter(
                |t| matches!(t, Target::Resource { erp: e, .. } | Target::Slice { erp: e, .. } if e == erp),
            )
            .cloned()
            .collect();
        for target in inside {
            self.write(target, origin, true);
        }
    }

    /// The `file.put` ops planned so far, each with its origin, source and target.
    pub fn file_puts(&self) -> impl Iterator<Item = (&Origin, &crate::asset::Source, &str)> {
        self.files.iter().filter_map(|op| match &op.op {
            AssetOp::File(FileOp::Put { source, target }) => Some((&op.origin, source, target.as_str())),
            _ => None,
        })
    }

    /// The `erp.copy-resource` ops planned so far that read a game archive, each with that archive, the resource and
    /// the name it gets.
    pub fn game_copies(&self) -> impl Iterator<Item = (&str, &str, &str)> {
        self.erp.iter().filter_map(|op| match &op.op {
            AssetOp::Erp(ErpOp::CopyResource {
                from_erp: Some(from_erp),
                resource,
                rename,
                ..
            }) => Some((
                from_erp.as_str(),
                resource.as_str(),
                rename.as_deref().unwrap_or(resource),
            )),
            _ => None,
        })
    }

    pub fn retarget_groups(&mut self, from: &str, to: &str) {
        for op in &mut self.planned.runtime {
            if let AssetOp::Group(GroupOp::Register { erp: Some(erp), .. }) = &mut op.op
                && erp == from
            {
                to.clone_into(erp);
            }
        }
    }

    /// Leaves out the `file.put`s and ERP ops that change `archive`, except those of the addons `keep`
    /// takes, and names the addons that had some.
    pub fn drop_archive_edits(&mut self, archive: &str, keep: impl Fn(&str) -> bool) -> BTreeSet<String> {
        let same = |rel: &str| rel.eq_ignore_ascii_case(archive);
        let mut dropped = BTreeSet::new();
        self.files.retain(|op| {
            let out = !keep(&op.origin.addon)
                && matches!(&op.op, AssetOp::File(FileOp::Put { target, .. }) if same(target));
            if out {
                dropped.insert(op.origin.addon.clone());
            }
            !out
        });
        self.erp.retain_mut(|op| {
            if keep(&op.origin.addon) {
                return true;
            }
            let AssetOp::Erp(e) = &mut op.op else {
                return true;
            };
            if !crate::erp::writes(e).into_iter().any(same) {
                return true;
            }
            dropped.insert(op.origin.addon.clone());
            let ErpOp::Overlay { erps, .. } = e else {
                return false;
            };
            erps.retain(|rel| !same(rel));
            !erps.is_empty()
        });
        self.forget_writers(archive, keep);
        dropped
    }

    // Takes the addons `keep` doesn't take out of what is recorded as changing `archive`.
    fn forget_writers(&mut self, archive: &str, keep: impl Fn(&str) -> bool) {
        let same = |rel: &str| rel.eq_ignore_ascii_case(archive);
        let inside = |t: &Target| match t {
            Target::Resource { erp, .. } | Target::Slice { erp, .. } => same(erp),
            Target::File(rel) => same(rel),
            _ => false,
        };
        self.writers.retain(|target, writers| {
            if inside(target) {
                writers.retain(|o| keep(&o.addon));
            }
            !writers.is_empty()
        });
        let ranks = &self.ranks;
        self.planned.conflicts.retain_mut(|c| {
            if !inside(&c.target) {
                return true;
            }
            c.overridden.retain(|o| keep(&o.addon));
            if !keep(&c.winner.addon) {
                let rank = |o: &Origin| ranks.iter().position(|r| r == o);
                let latest = (0..c.overridden.len()).max_by_key(|&i| rank(&c.overridden[i]));
                let Some(latest) = latest else {
                    return false;
                };
                c.winner = c.overridden.remove(latest);
                self.writers
                    .entry(c.target.clone())
                    .or_insert_with(|| vec![c.winner.clone()]);
            }
            !c.overridden.is_empty()
        });
        for (addon, touched) in &mut self.touched {
            if !keep(addon) {
                touched.other.retain(|t| !inside(t));
            }
        }
    }

    /// Makes the ERP ops that change or read `from` change or read `to` instead.
    pub fn retarget_archive_edits(&mut self, from: &str, to: &str) {
        let same = |rel: &str| rel.eq_ignore_ascii_case(from);
        let inside =
            |t: &Target| matches!(t, Target::Resource { erp, .. } | Target::Slice { erp, .. } if same(erp));
        self.writers.retain(|t, _| !inside(t));
        self.planned.conflicts.retain(|c| !inside(&c.target));
        for touched in self.touched.values_mut() {
            touched.other.retain(|t| !inside(t));
        }
        let change = |erp: &mut String| {
            let hit = same(erp);
            if hit {
                to.clone_into(erp);
            }
            hit
        };
        let mut ops = std::mem::take(&mut self.erp);
        for op in &mut ops {
            let AssetOp::Erp(e) = &mut op.op else {
                continue;
            };
            let moved = match e {
                ErpOp::ReplaceResource { erp, .. }
                | ErpOp::AddResource { erp, .. }
                | ErpOp::PutResource { erp, .. }
                | ErpOp::RemoveResource { erp, .. }
                | ErpOp::MergeSlices { erp, .. }
                | ErpOp::AppendSlices { erp, .. }
                | ErpOp::SetMaterial { erp, .. } => change(erp),
                ErpOp::CopyResource { erp, from_erp, .. } => {
                    if let Some(source) = from_erp {
                        change(source);
                    }
                    change(erp)
                }
                ErpOp::PatchPkg { erp, edits, .. } => {
                    for edit in edits {
                        if let PkgEdit::CloneEntry { from: Some(t), .. } = edit {
                            change(&mut t.erp);
                        }
                    }
                    change(erp)
                }
                ErpOp::Overlay { erps, .. } => {
                    let mut any = false;
                    for erp in erps {
                        any |= change(erp);
                    }
                    any
                }
                ErpOp::AddMipmaps { .. } => false,
            };
            if moved {
                self.record(op);
            }
        }
        self.erp = ops;
    }

    pub fn registered_groups(&self) -> impl Iterator<Item = &str> {
        self.writers.keys().filter_map(|t| match t {
            Target::Group(group) => Some(group.as_str()),
            _ => None,
        })
    }

    /// The origin that writes any of `targets` last in load order.
    pub fn last_writer(&self, targets: &[Target]) -> Option<&Origin> {
        self.who_writes().last_writer(targets)
    }

    /// The part of the planner that answers [`Self::last_writer`], which several threads can ask.
    pub fn who_writes(&self) -> WhoWrites<'_> {
        WhoWrites {
            writers: &self.writers,
            ranks: &self.ranks,
        }
    }

    pub fn features(&self) -> Vec<Kind> {
        self.features
            .experimental
            .intersection(self.opt_in)
            .copied()
            .collect()
    }
}

impl Planner<'_> {
    pub fn pending_lang(&self) -> impl Iterator<Item = &Op> {
        self.planned
            .runtime
            .iter()
            .chain(self.files.iter())
            .filter(|op| matches!(op.op, AssetOp::Lang(_)))
    }
}
