mod addons;
mod ahead;
mod archives;
mod broadcast;
mod buildhash;
mod career_tracks;
mod cars;
mod database;
pub(crate) mod digests;
mod failure;
mod files;
mod finish;
pub(crate) mod frames;
mod hooks;
mod inputs;
mod loader;
mod lock;
mod op_files;
mod originals;
mod package_ids;
mod picture;
mod registry;
mod run;
mod saved;
mod setup;
pub mod sound_bundles;
mod start;
mod tracks;
mod vp_tables;

use std::collections::BTreeMap;
use std::ops::ControlFlow;
use std::path::PathBuf;
use std::sync::Arc;

use self::ahead::Ahead;
use self::hooks::Hooks;
use self::inputs::Inputs;
use self::originals::check_originals;
use self::run::Run;
use self::saved::Saved;
use self::setup::Setup;
use self::start::{AsBuilt, Start};
use crate::addons::build_tracks::BuildTracks;
use crate::addons::settings::{OnAddons, SessionSettings};
use crate::asset::Op;
use crate::content::runtime_assets::Runtime;
use crate::game_folder::busy::CancelWatch;
use crate::games::TextureFault;
use crate::install::{Game, Plan};
use crate::launcher::ProfileTracks;
use crate::planner::{Conflict, Planner};
use crate::profile::conflicts::Report;
use crate::profile::resolver::{Discover, resolve_with};
use crate::store::Store;
use crate::{Error, Result};

pub use self::career_tracks::{CareerTracks, career_tracks};
pub use self::failure::{check_refusal, named, out_of_room, refused_fix, stale_text};
pub use self::loader::{Plugins, build_menus, plugin_files, screen_files};
pub use self::lock::{BuildLock, lock};
pub use self::op_files::read_op_file;
pub use self::originals::{BadCarArchive, bad_car_archives, heal_stale, original, stock_max_ids};
pub use self::tracks::{TrackPackages, track_packages};

pub const GVDB: &str = "game_package/gamedatabases/gamedatabases.2025.bin";
pub const PLAN_FILE: &str = "plan.json";
pub const SAVED_FILE: &str = "built.json";
const SAVED_VERSION: u32 = 3;
const PACKED_AGE: std::time::Duration = std::time::Duration::from_secs(30 * 24 * 3600);
/// The compressed frames kept between builds, least recently used dropped first. With the age limit alone the
/// cache grew past 6 GB on a PC that rebuilds many track addons; the frames a build reuses are the recent ones.
const PACKED_BYTES: u64 = 3 << 30;
/// How long another profile's latest build keeps its cache folders after it was last built.
const OTHER_PROFILE_AGE: std::time::Duration = std::time::Duration::from_secs(14 * 24 * 3600);
const ARCHIVE_AGE: std::time::Duration = std::time::Duration::from_secs(3 * 24 * 3600);
/// How long a refit of an archive's frames stays unused, within [`ARCHIVE_BYTES`] like every archive.
const FRAMES_AGE: std::time::Duration = std::time::Duration::from_secs(14 * 24 * 3600);
/// The rebuilt archives kept between builds, but for those an overlay links: they take no room of their own.
const ARCHIVE_BYTES: u64 = 10 << 30;
pub const ADDONS_DIR: &str = "addons";
const LOCK_FILE: &str = "build.lock";

#[derive(Debug, Clone, Default)]
pub struct Built {
    pub buildhash: String,
    pub overlay: PathBuf,
    pub order: Vec<String>,
    pub plan: Plan,
    pub lines: Vec<String>,
    pub warnings: Vec<String>,
    /// Every side-data finding of the add-row copies, tagged; see [`crate::dbedit::deps::Report`].
    pub side_data: Vec<String>,
    pub settings: Option<SessionSettings>,
    pub conflicts: Vec<Conflict>,
    pub waiting: Vec<Op>,
    pub report: Report,
    /// Each addon's added rows with a stat id, its `track.add` track rows among them, as `<table>.<row>/<label>` to
    /// the id the build gave.
    pub row_ids: BTreeMap<String, BTreeMap<String, i64>>,
    /// The same for each track an addon adds whose row the game's database already had, the game's own tracks aside.
    pub game_rows: BTreeMap<String, BTreeMap<String, i64>>,
    /// Each sponsor an addon adds, by code, with that addon.
    pub sponsors: BTreeMap<String, String>,
    /// A line for each decal set the addons add, or None where the build did not look.
    pub decal_sets: Option<Vec<String>>,
    /// The track addons left out because the game's track lists are full.
    pub track_limit: Option<crate::tracks::TrackLimit>,
    /// The build restored a saved build with the same hash instead of building again.
    pub reused: bool,
    /// The archives this build linked from the cache.
    pub linked: crate::erp::Links,
}

impl Built {
    /// Puts `src` in the plan as the game file `rel` it replaces; a second replacement is an error.
    fn replace(&mut self, rel: String, src: PathBuf) -> Result<()> {
        match self.plan.data.insert(rel.clone(), src) {
            Some(_) => Err(Error::Map(format!("{rel} is replaced twice"))),
            None => Ok(()),
        }
    }

    /// Puts `src` in the plan as the loader file `rel`; a second file there is an error.
    fn place_loader(&mut self, rel: String, src: PathBuf) -> Result<()> {
        match self.plan.loader.insert(rel.clone(), src) {
            Some(_) => Err(Error::Other(format!("{rel} is placed twice"))),
            None => Ok(()),
        }
    }
}

pub fn source_dir(store: &Store, addon: &str, root: crate::asset::Root) -> PathBuf {
    match root {
        crate::asset::Root::Addon => store.addon_dir(addon),
        crate::asset::Root::Data => store.addon_data_dir(addon),
        crate::asset::Root::Cache => store.addon_cache_dir(addon),
    }
}

pub fn build(store: &Store, profile: &str, game: &Game) -> Result<Built> {
    let room = || crate::platform::disk::free_space(&store.root).map_or(0, |free| free >> 20);
    let before = room();
    let built = build_healing(store, profile, game).map_err(|e| out_of_room(&store.root, e));
    note_decal_sets(built.as_ref().ok().and_then(|b| b.decal_sets.as_deref()));
    crate::diagnostics::phases::note(format!(
        "space data drive: {before} MB free before the build, {} MB after",
        room()
    ));
    built
}

fn note_decal_sets(sets: Option<&[String]>) {
    use crate::diagnostics::phases::note;
    use crate::diagnostics::send_logs::decals::{LISTED, UNLISTED};
    let Some(sets) = sets else {
        note(format!("{LISTED}{UNLISTED}"));
        return;
    };
    note(format!("{LISTED}{}", sets.len()));
    for line in sets {
        note(line.clone());
    }
}

fn build_healing(store: &Store, profile: &str, game: &Game) -> Result<Built> {
    let mut healed: Vec<String> = Vec::new();
    let mut notes = Vec::new();
    loop {
        match build_as(store, profile, game, false) {
            Err(Error::StaleInput { rel, detail }) => {
                let note = match healed.contains(&rel) {
                    true => None,
                    false => heal_stale(&store.root, game, &rel)?,
                };
                let Some(note) = note else {
                    return Err(Error::Other(stale_text(&detail, &rel, false)));
                };
                notes.push(format!("stale: {note}"));
                healed.push(rel);
            }
            Ok(mut built) => {
                built.lines.splice(0..0, notes);
                return Ok(built);
            }
            Err(e) => return Err(e),
        }
    }
}

/// What [`track_limit`] found and how its check went.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TrackLimitCheck {
    /// The tracks the on addons add with `track.add`.
    pub added: usize,
    /// The track addons left out because the game's track lists are full.
    pub limit: Option<crate::tracks::TrackLimit>,
    /// How many tracks the game has room for.
    pub room: crate::tracks::TrackRoom,
    /// How long reading the profile and counting its tracks took.
    pub counting: std::time::Duration,
    /// Whether the tracks were fitted to the game's track lists: false when too few are on to fill them.
    pub fitted: bool,
    /// How long reading the tracks' op files and fitting them to the lists took.
    pub fitting: std::time::Duration,
}

/// The track addons `profile` would lose to the game's full track lists: the tracks the on addons' op files and
/// track records add, fitted to the lists the way a build fits them, without planning or placing the rest of the
/// build and without starting any addon's program. `std16` is [`crate::stdlib::deps::read_all`] of the installed
/// addons and `in_room` whether the start is a room's. None, and no fitting, when too few tracks are on to fill the lists.
pub fn track_limit(
    store: &Store,
    profile: &str,
    game: &Game,
    std16: &BTreeMap<String, crate::stdlib::deps::Std>,
    in_room: bool,
) -> Result<TrackLimitCheck> {
    let started = std::time::Instant::now();
    let addons = store.registry()?.manifests();
    let AsBuilt { profile: p, .. } = start::as_built(store, profile, &addons)?;
    let discover = Discover::saved(&store.root);
    let order = resolve_with(&p, &addons, &discover)?.order;
    let mut check = TrackLimitCheck {
        added: crate::tracks::added_count(store, &order, &addons),
        room: crate::tracks::TrackRoom::for_build(store, profile, &game.dir, in_room).0,
        counting: started.elapsed(),
        ..TrackLimitCheck::default()
    };
    if !crate::tracks::may_fill_track_lists(check.added) {
        return Ok(check);
    }
    let fitting = std::time::Instant::now();
    if let Some(stop) = crate::stdlib::deps::for_order(profile, &order, &addons, std16, &discover).stop_text()
    {
        return Err(Error::Dependencies(stop));
    }
    let mut on = OnAddons::new(order.iter().filter_map(|id| addons.get(id)));
    let shipped = originals::Shipped::new(&store.root, game);
    start::trackless_options(store, &shipped, &p, &order, &addons, &mut on);
    let ops = tracks::track_ops(store, &p, &on, &order, &addons, std16)?;
    let fit = tracks::fit_tracks(store, game, &addons, &order, std16, &p, ops, in_room)?;
    check.fitted = true;
    check.room = fit.room.unwrap_or(check.room);
    check.limit = fit.limit;
    check.fitting = fitting.elapsed();
    Ok(check)
}

/// One build of a profile once its addons are read: the state every later stage changes.
struct Pipeline<'a, 'p> {
    run: Run<'a>,
    planner: Planner<'p>,
    runtime: Runtime,
    built: Built,
    session: SessionSettings,
    /// The cache folders the build uses, which the cache prune keeps.
    caches: Vec<PathBuf>,
    split_later: Vec<tracks::SplitLater>,
}

impl Pipeline<'_, '_> {
    /// The tracks of the game database just written and the addons whose build hooks were told others, when any
    /// were.
    fn told_others(&self, inputs: &Inputs) -> Result<Option<(ProfileTracks, Vec<String>)>> {
        if !self.run.tracks.asked() {
            return Ok(None);
        }
        let made = crate::tracks::of_overlay(
            &self.run.store.root,
            self.run.game,
            &self.built.overlay,
            &self.built.buildhash,
            &inputs.tracks.planned(),
        )?;
        let addons = self.run.tracks.told_others(&made);
        Ok((!addons.is_empty()).then_some((made, addons)))
    }
}

/// A `checking` build gives addon build hooks a host that lists addons but
/// cannot install, remove, turn on or move them.
pub(crate) fn build_as(store: &Store, profile: &str, game: &Game, checking: bool) -> Result<Built> {
    let built = build_inner(store, profile, game, checking, false)?.expect("full build");
    Ok(with_sound_bundles(store, game, built))
}

/// Check the normal build inputs and reuse a valid overlay, stopping before
/// writing a new build if those inputs changed.
pub fn build_cached(store: &Store, profile: &str, game: &Game) -> Result<Option<Built>> {
    let built = build_inner(store, profile, game, false, true).map_err(|e| out_of_room(&store.root, e))?;
    Ok(built.map(|built| with_sound_bundles(store, game, built)))
}

fn with_sound_bundles(store: &Store, game: &Game, mut built: Built) -> Built {
    let warning = sound_bundles::check(
        &game.dir,
        [&built.plan.data, &built.plan.added, &built.plan.loader],
        built.order.iter().map(|id| store.addon_dir(id)),
    );
    built.warnings.extend(warning);
    built
}

/// What one pass of a build leaves to the next: the tracks it made, whether the hooks were told of them, every
/// hook's reply, and the imported mods whose database ops the next one leaves out.
#[derive(Default)]
struct Again {
    tracks: Arc<BuildTracks>,
    told: bool,
    replies: BTreeMap<String, crate::asset::AssetBatch>,
    left_out_db: BTreeMap<String, Vec<String>>,
}

/// Builds the profile, a second time from the start when a hook that asked for the profile's tracks replies
/// something else once it is told the build's own: the hooks run before the tracks are in the game database, so
/// they are told the last build's. It also starts again, without their database ops, when imported mods leave a
/// line-up without one of its entrants.
fn build_inner(
    store: &Store,
    profile: &str,
    game: &Game,
    checking: bool,
    cached_only: bool,
) -> Result<Option<Built>> {
    let mut again = None;
    loop {
        match build_pass(store, profile, game, checking, cached_only, again.take())? {
            ControlFlow::Break(mut built) => {
                if let Some(built) = &mut built {
                    crate::content::texture_scan::drop_left_out_warnings(&built.overlay, &mut built.warnings);
                }
                return Ok(built);
            }
            ControlFlow::Continue(next) => again = Some(next),
        }
    }
}

/// One pass over the build: what it built, or what the next pass starts from. The hooks are told of the build's
/// tracks once, and each other pass leaves out one more imported mod, so the passes end.
fn build_pass(
    store: &Store,
    profile: &str,
    game: &Game,
    checking: bool,
    cached_only: bool,
    again: Option<Again>,
) -> Result<ControlFlow<Option<Built>, Again>> {
    #[cfg(test)]
    tests::told_tracks::count(|work| work.passes += 1);
    let Again {
        tracks,
        told,
        replies,
        left_out_db,
    } = again.unwrap_or_default();
    let registry = store.registry()?;
    let addons = registry.manifests();
    let shipped = originals::Shipped::new(&store.root, game);
    let Start {
        settings,
        order,
        on,
        mut std16,
        lent,
        mut built,
    } = Start::read(store, profile, &addons, &shipped)?;
    let packer = swofty_formats::erp::Packer::cached(setup::packed_dir(store)).deferring(true);
    let cancelled = CancelWatch::new(&store.root, CancelWatch::EVERY);
    let run = Run {
        started: std::time::SystemTime::now(),
        store,
        game,
        profile,
        checking,
        cancelled: &cancelled,
        addons: &addons,
        order: &order,
        settings: &settings,
        on: &on,
        packer: &packer,
        tracks: &tracks,
        left_out_db: &left_out_db,
    };
    if settings.is_vanilla() {
        built.report = start::report(run);
        built.plan = Plan::vanilla();
        return Ok(ControlFlow::Break(Some(built)));
    }
    let _lock = lock(store, profile)?;
    let mut hooks = match setup::loader_features() {
        Ok(features) => Hooks::start(run, &registry, &features, replies),
        Err(_) => Hooks::default(),
    };
    built.warnings.extend(start::career_warnings(run, &shipped));
    for short in crate::content::texture_scan::known_short_textures(run.store, &built.order) {
        let name = run.origin_name(&short.addon);
        let place = short.place();
        match short.fault {
            TextureFault::Short => built.warnings.push(format!(
                "incomplete texture: {name}: {place}: {} byte(s) where its header needs {}; it was not left out",
                short.have, short.need
            )),
            TextureFault::StaleStream => built
                .lines
                .push(format!("texture: {name}: {place}: old stream descriptor")),
        }
    }
    drop(shipped);
    built.report = start::report(run);
    check_originals(&store.root, game)?;
    crate::now_doing("reading the addons");
    let setup = Setup::read(run, &mut built)?;
    let (mut pipeline, inputs) = Inputs::read(
        run,
        &setup,
        &registry,
        &mut hooks,
        &mut std16,
        lent.is_some(),
        built,
    )?;
    if let Some(saved) = Saved::load(&pipeline.built.overlay, &pipeline.built.buildhash).filter(|s| {
        if cached_only {
            s.usable_with_install(store, game, true)
        } else {
            s.usable(store, game)
        }
    }) {
        return pipeline
            .reuse(saved, inputs)
            .map(|built| ControlFlow::Break(Some(built)));
    }
    if cached_only {
        return Ok(ControlFlow::Break(None));
    }
    run.cancel()?;
    // The record goes first: a removal or a build that stops part way must not leave it beside other files.
    std::fs::remove_file(pipeline.built.overlay.join(SAVED_FILE)).ok();
    std::fs::remove_dir_all(&pipeline.built.overlay).ok();
    pipeline.planner.leave_out_db(&left_out_db);
    for l in &pipeline.built.report.left_out_db {
        let line = crate::planner::lost_entrants_line(&l.name, &l.entrants);
        pipeline.built.warnings.push(line);
    }
    crate::now_doing("editing the game database");
    let (edits, places) = crate::diagnostics::phases::time_part("build.database.edit", || {
        pipeline.edit_database(&inputs, &std16)
    })
    .map_err(|e| run.without_left_out(e))?;
    if let Some((id, entrants)) = &edits.entrant_breaker {
        crate::diagnostics::phases::note(
            "database: an imported mod leaves line-ups without their entrants; building again without its database changes",
        );
        let replies = hooks.replies();
        let mut left_out_db = left_out_db.clone();
        left_out_db.insert(id.clone(), entrants.clone());
        return Ok(ControlFlow::Continue(Again {
            tracks: Arc::clone(&tracks),
            told,
            replies,
            left_out_db,
        }));
    }
    match pipeline.told_others(&inputs)? {
        Some(_) if told => pipeline.built.lines.push(
            "hooks: the build's tracks changed again after the build hooks were told of them; kept as built"
                .into(),
        ),
        Some((made, addons)) => {
            let tracks = Arc::new(BuildTracks::of(made));
            let changed =
                crate::diagnostics::phases::time_part("build.hooks_again", || {
                    hooks.ask_again(run, &registry, &setup.features, &addons, &tracks)
                })? | registry::changed_since(&inputs.hook_files, &registry::hook_files(run, &registry));
            if changed {
                std::fs::remove_dir_all(&pipeline.built.overlay).ok();
                crate::diagnostics::phases::note(
                    "hooks: a build hook replies something else for the build's tracks; building again with it",
                );
                let replies = hooks.replies();
                return Ok(ControlFlow::Continue(Again {
                    tracks,
                    told: true,
                    replies,
                    left_out_db: left_out_db.clone(),
                }));
            }
        }
        None => {}
    }
    // Not sooner: a Play that reuses its last build would only be slower for it, and so would the database.
    let ahead = match frames::off() {
        true => Ahead::default(),
        false => Ahead::start(&store.root.join("cache"), &inputs::refits_path(store, profile)),
    };
    if let Some(places) = &places {
        crate::diagnostics::phases::time_part("build.database.place", || {
            pipeline.place_tracks(&inputs.tracks, places)
        })?;
    }
    pipeline
        .built
        .warnings
        .extend(registry::setup_layout_warnings(run, &std16));
    let menu_kept =
        crate::diagnostics::phases::time_part("build.database.menus", || pipeline.track_menus(&inputs))?;
    run.cancel()?;
    crate::now_doing("editing the car files");
    let ers_maps =
        crate::diagnostics::phases::time_part("build.database.cars", || pipeline.car_archives(&inputs))?;
    run.cancel()?;
    let archives = pipeline.apply_archives(&inputs, &ers_maps, &menu_kept)?;
    run.cancel()?;
    crate::now_doing("placing files");
    pipeline.place_files(&inputs, archives, &ers_maps)?;
    pipeline.split_track_archives()?;
    crate::diagnostics::phases::time_part("build.vp_tables", || {
        pipeline.fit_velocity_tables(&inputs.tracks)
    })?;
    let intact = crate::diagnostics::phases::time_part("build.frames", || {
        pipeline.fit_frames(&inputs.tracks, &ahead)
    })?;
    drop(ahead);
    if !intact {
        crate::diagnostics::phases::note(
            "frames: a placed track changed since a build kept it; building again with the track placed anew",
        );
        return Ok(ControlFlow::Continue(Again {
            tracks: Arc::clone(&tracks),
            told,
            replies: hooks.replies(),
            left_out_db: left_out_db.clone(),
        }));
    }
    crate::now_doing("placing files");
    pipeline.loader_files(&inputs, &edits, &std16)?;
    pipeline
        .finish(inputs, edits, &setup)
        .map(|built| ControlFlow::Break(Some(built)))
}

/// Drops the parsed game database, packages and names a build leaves cached, for a process that is about to wait
/// for the game. Whatever asks for one again reads it again.
pub fn forget_caches() {
    crate::dbedit::Catalog::forget();
    crate::ui::check::forget();
    crate::saves::vault::career_names::forget();
}

#[cfg(test)]
mod tests;
