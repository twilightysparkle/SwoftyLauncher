//! The build hooks of the addons on, each called on a worker as soon as the build knows its load order and
//! options, so a helper answers while the build checks and reads everything before it. A reply is taken at its
//! addon's place in the load order, so the build reads it exactly as it would a call made there.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::thread::JoinHandle;

use super::buildhash::{BuildHash, SourceStamps};
use super::digests::Digests;
use super::failure::while_doing;
use super::run::Run;
use crate::Result;
use crate::addons::build_tracks::BuildTracks;
use crate::addons::helper::HookRun;
use crate::addons::registry::{Entry, Host, Registry};
use crate::asset::{AssetBatch, AssetOp, Features};
use crate::launcher::BuildCx;

/// A hook's ops, lines and fields, and whether a helper ran its build or reused its kept reply.
pub(super) type Reply = (AssetBatch, Option<HookRun>);

/// What a hook replied and the stamps of the files its ops read, which is all the build takes from it.
#[derive(PartialEq)]
struct Taken {
    batch: AssetBatch,
    sources: SourceStamps,
}

impl Taken {
    /// Without the paths the hook read, which only say when its kept reply holds.
    fn new(mut batch: AssetBatch, sources: SourceStamps) -> Self {
        batch.reads = None;
        Self { batch, sources }
    }
}

/// The hook calls of one build, by addon.
#[derive(Default)]
pub(super) struct Hooks {
    features: Features,
    calls: BTreeMap<String, JoinHandle<Result<Reply>>>,
    /// The replies the build's first pass got, which its second one takes instead of calling the hooks again.
    given: BTreeMap<String, AssetBatch>,
    taken: BTreeMap<String, Taken>,
}

impl Hooks {
    /// Starts the build hook of every addon in `run`'s order whose ops aren't all declared. An addon whose host
    /// can't be made, or whose worker can't start, is left to be called in place, and one of `given` isn't called.
    pub fn start(
        run: Run,
        registry: &Registry,
        features: &Features,
        given: BTreeMap<String, AssetBatch>,
    ) -> Self {
        let ids = run.order.iter().filter(|id| !given.contains_key(*id));
        Self {
            calls: Self::calls(run, registry, features, ids),
            features: features.clone(),
            given,
            taken: BTreeMap::new(),
        }
    }

    fn calls<'i>(
        run: Run,
        registry: &Registry,
        features: &Features,
        ids: impl Iterator<Item = &'i String>,
    ) -> BTreeMap<String, JoinHandle<Result<Reply>>> {
        let mut calls = BTreeMap::new();
        for id in ids {
            let Some(entry) = registry.get(id).filter(|e| !e.declared) else {
                continue;
            };
            let Ok(host) = Host::new(run.store, id, run.settings, Some(run.game)) else {
                continue;
            };
            let host = host.read_only(run.checking).for_build(run.tracks);
            let options = options(run, id);
            let kept = super::inputs::hook_reply_path(run.store, run.profile, id);
            let (entry, features, addon) = (entry.clone(), features.clone(), id.clone());
            let worker = std::thread::Builder::new()
                .name(format!("hook {id}"))
                .spawn(move || call(&entry, &host, &options, &features, &kept, &addon));
            if let Ok(worker) = worker {
                calls.insert(id.clone(), worker);
            }
        }
        calls
    }

    /// The reply of `id`'s hook: the one given or started for `features`, else of a call made in place.
    pub fn reply(&mut self, run: Run, entry: &Entry, features: &Features, id: &str) -> Result<Reply> {
        if let Some(batch) = self.given.remove(id) {
            return Ok((batch, None));
        }
        if let Some(reply) = self.take(id, features) {
            return reply;
        }
        let host = Host::new(run.store, id, run.settings, Some(run.game))?
            .read_only(run.checking)
            .for_build(run.tracks);
        let kept = super::inputs::hook_reply_path(run.store, run.profile, id);
        call(entry, &host, &options(run, id), features, &kept, id)
    }

    /// Remembers what the build took from `id`'s hook.
    pub fn keep(&mut self, id: &str, batch: &AssetBatch, sources: SourceStamps) {
        self.taken
            .insert(id.to_owned(), Taken::new(batch.clone(), sources));
    }

    /// Calls the hooks of `addons` once more, now that the build has `tracks`, and says whether any of them gives
    /// the build something else than it took: other ops, fields, lines or warnings, or another file.
    pub fn ask_again(
        &mut self,
        run: Run,
        registry: &Registry,
        features: &Features,
        addons: &[String],
        tracks: &Arc<BuildTracks>,
    ) -> Result<bool> {
        run.cancel()?;
        let run = Run { tracks, ..run };
        self.calls = Self::calls(run, registry, features, addons.iter());
        self.features = features.clone();
        let digests = Digests::load(super::inputs::source_digests_path(run.store, run.profile));
        let mut hash = BuildHash::with_digests(digests);
        let mut changed = false;
        for id in addons {
            let Some(entry) = registry.get(id) else { continue };
            let (batch, ran) = self.reply(run, entry, features, id)?;
            run.cancel()?;
            if let Some(ran) = ran {
                crate::diagnostics::phases::note(format!("hook {id} asked again, {ran}"));
            }
            let ops: Vec<AssetOp> = batch.ops.iter().map(|op| op.op.clone()).collect();
            let sources = hash.sources(run.store, id, &ops)?;
            let now = Taken::new(batch, sources);
            changed |= self.taken.get(id) != Some(&now);
            self.taken.insert(id.clone(), now);
        }
        Ok(changed)
    }

    /// Every hook's last reply, for the build's second pass.
    pub fn replies(&mut self) -> BTreeMap<String, AssetBatch> {
        std::mem::take(&mut self.taken)
            .into_iter()
            .map(|(id, taken)| (id, taken.batch))
            .collect()
    }

    /// The reply of `id`'s hook if it was started for `features`, which a panic in it ends with; None leaves the
    /// call to be made in place.
    fn take(&mut self, id: &str, features: &Features) -> Option<Result<Reply>> {
        let worker = self.calls.remove(id)?;
        let reply = worker
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
        (self.features == *features).then_some(reply)
    }
}

impl Drop for Hooks {
    /// Waits for the calls a build that stopped early never took, as it would have waited for a call in place.
    fn drop(&mut self) {
        for (_, worker) in std::mem::take(&mut self.calls) {
            worker.join().ok();
        }
    }
}

/// The values of `id`'s options the build's profile gives.
fn options(run: Run, id: &str) -> BTreeMap<String, serde_json::Value> {
    let m = &run.addons[id];
    m.options
        .iter()
        .map(|o| (o.id.clone(), run.on.value(run.settings, m, o)))
        .collect()
}

/// Calls `id`'s build hook: through the helper's kept reply for a helper, or the addon's own build.
fn call(
    entry: &Entry,
    host: &Host,
    options: &BTreeMap<String, serde_json::Value>,
    features: &Features,
    kept: &Path,
    id: &str,
) -> Result<Reply> {
    let cx = BuildCx {
        cx: host.cx(),
        options,
        features,
    };
    match &entry.plugin {
        Some(plugin) => plugin.build_kept(&cx, kept),
        None => entry.addon.build(&cx).map(|batch| (batch, None)),
    }
    .map_err(|e| while_doing(format_args!("building {id}"), e.into()))
}
