use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use swofty_formats::erp::Packer;
use swofty_formats::gvdb::Gvdb;

use super::buildhash::BuildHash;
use super::database::TrackPlaces;
use super::failure::loader_missing;
use super::inputs::Inputs;
use super::op_files::read_op_file;
use super::registry::replaced_operations;
use super::run::Run;
use super::{Built, GVDB, Pipeline, original, source_dir};
use crate::activation::place::{
    ASSET_ROOT, AiCopy, AiTeam, LayerWorld, PlaceInput, Placement, SLOTS, STAND_IN_TEAM, ai_alias_lines,
    ai_root, ai_scaled_lines, group_erp, missing_worlds, place, room_for, shared_ai, slot_asset_group,
    slot_file, split_archive, stock_line_archive, stock_track_file, track_file, track_group,
};
use crate::activation::season_ai::{LATER_AI, Original, Reference, STOCK_TEAMS, SeasonAi};
use crate::activation::ui::{Kept, MapUi, build_ui, plan_lists};
use crate::addons::builtin::loader_dir;
use crate::addons::settings::OnAddons;
use crate::asset::{AssetOp, GroupOp, LangOp, Op, Origin, TrackOp};
use crate::asset::{FileKind, Kind};
use crate::content::track_package::{TrackPackage, Unusable};
use crate::erp::{reads, writes};
use crate::game_folder::baseline::{Baseline, sha256_opt};
use crate::game_folder::placed::Placed;
use crate::install::Game;
use crate::manifest::{AddonManifest, relative_inside};
use crate::online::multiplayer::matching::CAREER_PROFILE;
use crate::online::server::usage::label;
use crate::planner::{Planner, Route, Target};
use crate::profile::Profile;
use crate::stdlib::deps::Std;
use crate::store::Store;
use crate::tools::archive::safe_component;
use crate::{Error, Result, io_err};

pub type TrackPackages = (Vec<(PathBuf, TrackPackage, Origin)>, Vec<(Origin, Unusable)>);

/// The packages `track.add` ops add, and the ones a build leaves out.
pub fn track_packages(store: &Store, ops: Vec<Op>) -> Result<TrackPackages> {
    let mut out: Vec<(PathBuf, TrackPackage, Origin)> = Vec::new();
    let mut left_out = Vec::new();
    for op in ops {
        let AssetOp::Track(TrackOp::Add { source }) = op.op else {
            continue;
        };
        let dir = source.resolve(&source_dir(store, &op.origin.addon, source.root))?;
        let pkg = match crate::content::track_package::read_package(&dir) {
            Ok(pkg) => pkg,
            Err(why) => {
                left_out.push((op.origin, why));
                continue;
            }
        };
        if let Some((_, other, first)) = out.iter().find(|(_, p, _)| p.track_code == pkg.track_code) {
            let track = [&pkg.track_name, &other.track_name]
                .into_iter()
                .flatten()
                .map(|n| label(n))
                .find(|n| !n.is_empty())
                .unwrap_or_else(|| label(&pkg.track_code));
            return Err(Error::TrackTwice(added_twice(
                store,
                &track,
                &first.addon,
                &op.origin.addon,
            )));
        }
        out.push((dir, pkg, op.origin));
    }
    Ok((out, left_out))
}

/// The addons that both add `track`, by the names the Library shows; two with one name also show their ids.
fn added_twice(store: &Store, track: &str, first: &str, second: &str) -> String {
    let name = |id: &str| {
        AddonManifest::load(&store.addon_dir(id))
            .ok()
            .map(|m| label(&m.name))
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| id.to_owned())
    };
    let (one, two) = (name(first), name(second));
    if first == second {
        return format!(
            "Track {track} is added twice by {one}; update it or turn it off in the Library. If it is up to date, \
             its author has to fix it"
        );
    }
    let (one, two) = match one == two {
        true => (format!("{one} ({first})"), format!("{two} ({second})")),
        false => (one, two),
    };
    format!("Track {track} is added by both {one} and {two}; turn one of them off in the Library")
}

/// The build's track packages, fitted to the game's track lists.
pub(super) struct FittedTracks {
    /// The packages the build adds.
    pub tracks: Vec<(PathBuf, TrackPackage, Origin)>,
    /// The packages the build leaves out, and why.
    pub left_out: Vec<(Origin, Unusable)>,
    /// The addons whose track records the core adds in game.
    pub recorded: BTreeSet<String>,
    /// The code and name of each track the full lists leave out that no kept package adds.
    pub dropped: Vec<(String, String)>,
    /// The build's notice for the tracks the full lists leave out.
    pub warning: Option<String>,
    pub limit: Option<crate::tracks::TrackLimit>,
    /// The room the tracks were fitted to; none when too few are on to fill the game's lists.
    pub room: Option<crate::tracks::TrackRoom>,
    /// Whether the core has to lift the game's limit for this build.
    pub lifts_limit: bool,
}

/// The packages `ops` and the track records of `order` add, with the tracks past the game's track lists' room
/// left out, as a build and its track check both fit them.
/// `in_room` keeps to the game's own room, as for every start of a room.
#[allow(clippy::too_many_arguments)]
pub(super) fn fit_tracks(
    store: &Store,
    game: &Game,
    addons: &BTreeMap<String, AddonManifest>,
    order: &[String],
    std16: &BTreeMap<String, Std>,
    p: &Profile,
    ops: Vec<Op>,
    in_room: bool,
) -> Result<FittedTracks> {
    let (mut tracks, mut left_out) = track_packages(store, ops)?;
    let recorded = crate::tracks::with_records(order, std16);
    let (more, unusable) = crate::tracks::record_packages(store, order, std16, &tracks);
    tracks.extend(more);
    left_out.extend(unusable);
    let mut fitted = FittedTracks {
        tracks,
        left_out,
        recorded,
        dropped: Vec::new(),
        warning: None,
        limit: None,
        room: None,
        lifts_limit: false,
    };
    if !crate::tracks::may_fill_track_lists(fitted.tracks.len()) {
        return Ok(fitted);
    }
    let room = crate::tracks::TrackRoom::for_build(store, &p.name, &game.dir, in_room);
    fitted.room = Some(room.0);
    fitted.lifts_limit = crate::tracks::lifts_limit(room);
    let (listed, stock) = shipped_tracks(&original(&store.root, game, GVDB))?;
    let listed = listed.with_room(room);
    let season = crate::tracks::season_tracks(store, order, addons, &stock);
    let tracks = std::mem::take(&mut fitted.tracks);
    let (kept, full) =
        crate::tracks::fit_track_lists(&listed, tracks, &fitted.recorded, &p.calendar.weekends(), &season);
    fitted.tracks = kept;
    let names: Vec<String> = full
        .iter()
        .map(|((_, pkg, origin), _)| {
            let addon = addons
                .get(&origin.addon)
                .map_or(origin.addon.as_str(), |m| m.name.as_str());
            match pkg.display_name() == addon {
                true => addon.to_owned(),
                false => format!("{} ({addon})", pkg.display_name()),
            }
        })
        .collect();
    for (((_, pkg, _), _), name) in full.iter().zip(&names) {
        if !fitted
            .tracks
            .iter()
            .any(|(_, p, _)| p.track_code == pkg.track_code)
        {
            fitted.dropped.push((pkg.track_code.clone(), name.clone()));
        }
    }
    fitted.warning = crate::tracks::track_lists_full_warning(&listed, &names);
    let on = |weekends: &[String]| -> Vec<String> {
        full.iter()
            .zip(&names)
            .filter(|(((_, pkg, _), _), _)| {
                weekends
                    .iter()
                    .any(|w| crate::tracks::weekend_is_at(w, &pkg.track_code))
            })
            .map(|(_, name)| name.clone())
            .collect()
    };
    let mut sure = p.calendar.racing.clone();
    sure.retain(|w| !p.calendar.unsure.contains(w));
    let (racing, waiting) = (on(&sure), on(&p.calendar.waiting));
    let calendar = on(&p.calendar.weekends());
    fitted.limit = crate::tracks::TrackLimit::new(
        &listed,
        names,
        full.iter()
            .map(|((_, _, origin), _)| origin.addon.clone())
            .collect(),
    )
    .map(|limit| crate::tracks::TrackLimit {
        calendar,
        racing,
        waiting,
        career: p.name == CAREER_PROFILE,
        ..limit
    });
    fitted
        .left_out
        .extend(full.into_iter().map(|((_, _, origin), why)| (origin, why)));
    Ok(fitted)
}

/// The tracks the game database at `path` puts in the game's track lists and its shipped schedule, kept while the
/// file's size and time stay the same: the shipped database is the same for every build and check until the game
/// updates.
fn shipped_tracks(path: &Path) -> Result<(crate::tracks::ListedTracks, crate::tracks::Schedule)> {
    type Cached = (
        PathBuf,
        u64,
        Option<std::time::SystemTime>,
        (crate::tracks::ListedTracks, crate::tracks::Schedule),
    );
    static CACHE: std::sync::Mutex<Option<Cached>> = std::sync::Mutex::new(None);
    let meta = std::fs::metadata(path).map_err(io_err(path))?;
    let (len, modified) = (meta.len(), meta.modified().ok());
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, l, m, listed)) = cache.as_ref()
        && at == path
        && *l == len
        && *m == modified
        && modified.is_some()
    {
        return Ok(listed.clone());
    }
    let shipped = Gvdb::parse(&std::fs::read(path).map_err(io_err(path))?)?;
    let listed = (
        crate::tracks::ListedTracks::of(&shipped),
        crate::tracks::Schedule::of(&shipped),
    );
    *cache = Some((path.to_owned(), len, modified, listed.clone()));
    Ok(listed)
}

/// The `track.add` ops of the addons of `order`, from their asset op files as a build renders them, in load order.
/// Tracks an addon's program adds when a build runs it are not among them.
pub(super) fn track_ops(
    store: &Store,
    p: &Profile,
    on: &OnAddons,
    order: &[String],
    addons: &BTreeMap<String, AddonManifest>,
    std16: &BTreeMap<String, Std>,
) -> Result<Vec<Op>> {
    let replaced = replaced_operations(std16, loader_dir().as_deref());
    let mut ops = Vec::new();
    for id in order {
        let Some(m) = addons.get(id) else {
            continue;
        };
        let dir = store.addon_dir(id);
        for rel in &m.operations.assets {
            if replaced.get(id.as_str()).is_some_and(|r| r.replaces(rel)) {
                continue;
            }
            let file = read_op_file(&dir.join(rel), FileKind::Assets, m, p, on)?;
            ops.extend(
                file.ops
                    .into_iter()
                    .filter(|op| matches!(op, AssetOp::Track(_)))
                    .map(|op| Op {
                        op,
                        origin: Origin {
                            addon: id.clone(),
                            item: None,
                        },
                    }),
            );
        }
    }
    Ok(ops)
}

/// The tracks a build adds.
#[cfg_attr(test, derive(Default))]
pub(super) struct Tracks {
    /// Each track package kept, with its folder and the origin of the op that adds it, in load order.
    pub kept: Vec<(PathBuf, TrackPackage, Origin)>,
    /// The slot each kept track takes, when tracks go in slots rather than in asset groups of their own.
    pub slots: Vec<Option<&'static str>>,
    /// The addons whose track records add their rows in game.
    pub recorded: BTreeSet<String>,
    /// Circuit intros, opening shots and Time Trial backgrounds of kept tracks.
    pub videos: Vec<crate::tracks::TrackVideo>,
    /// The codes of the tracks left out that no kept track stands for.
    left_codes: Vec<String>,
    /// Whether the core has to lift the limit of the game's track lists.
    pub lifts_limit: bool,
}

impl Tracks {
    /// The kept tracks as the build's plan names them.
    pub fn planned(&self) -> Vec<crate::tracks::PlanTrack> {
        self.kept
            .iter()
            .map(|(_, pkg, origin)| crate::tracks::PlanTrack {
                code: pkg.track_code.clone(),
                name: pkg.track_name.clone().filter(|n| !n.trim().is_empty()),
                addon: Some(origin.addon.clone()),
            })
            .collect()
    }

    /// The tracks the ops and track records add, less the ones the game's track lists have no room for,
    /// each left-out one with a warning.
    pub fn fit(
        run: Run,
        planner: &mut Planner,
        built: &mut Built,
        std16: &mut BTreeMap<String, Std>,
    ) -> Result<Self> {
        let store = run.store;
        let FittedTracks {
            mut tracks,
            left_out,
            recorded,
            dropped,
            warning,
            limit,
            room: _,
            lifts_limit,
        } = fit_tracks(
            store,
            run.game,
            run.addons,
            run.order,
            std16,
            run.settings,
            planner.take_tracks(),
            false,
        )?;
        for (code, name) in &dropped {
            planner.leave_out_track(
                code,
                name,
                limit.as_ref().map_or(crate::tracks::TRACK_LIST_ROOM, |l| l.room),
            );
        }
        built.warnings.extend(warning);
        built.track_limit = limit;
        crate::tracks::keep_track_folders(store, &tracks, std16);
        for (origin, why) in &left_out {
            let name = run.name(&origin.addon);
            built
                .warnings
                .push(crate::tracks::left_out_line(&name, &origin.addon, why));
            planner.add_lenient(&origin.addon, &name);
        }
        let left_codes = left_out
            .iter()
            .filter_map(|(_, why)| why.code.as_deref())
            .filter(|c| !tracks.iter().any(|(_, p, _)| p.track_code == *c))
            .map(str::to_owned)
            .collect();
        let kept_codes = tracks
            .iter()
            .filter(|(_, _, o)| recorded.contains(&o.addon))
            .map(|(_, p, o)| (o.addon.clone(), p.track_code.clone()))
            .collect();
        let (mut videos, notes) =
            crate::tracks::track_videos(&store.addons_dir(), run.order, std16, &kept_codes);
        built.warnings.extend(notes);
        // A manifest's own names: defaults, so an addon's lang.set for the same key still wins. Without the
        // in-game loader the strings can't reach the game, so the track keeps its base track's names.
        let lang = planner.route(Kind::Lang) == Route::Runtime;
        for (dir, pkg, origin) in tracks.iter_mut().filter(|(_, _, o)| !recorded.contains(&o.addon)) {
            videos.extend(crate::tracks::package_video(
                dir,
                &origin.addon,
                pkg,
                &mut built.warnings,
            ));
            let strings = pkg.name_strings();
            if strings.is_empty() {
                continue;
            }
            if !lang {
                built.warnings.push(format!(
                    "{}: its manifest's names need the in-game loader; until then it shows its base track's names",
                    pkg.track_code
                ));
                pkg.names.clear();
                continue;
            }
            built.lines.push(format!(
                "{}: {} own name(s) from its manifest in {} language string(s)",
                pkg.track_code,
                pkg.name_overrides().len(),
                strings.len()
            ));
            for (language, key, value) in strings {
                planner.push(Op {
                    op: AssetOp::Lang(LangOp::Default { language, key, value }),
                    origin: origin.clone(),
                });
            }
        }
        Ok(Self {
            kept: tracks,
            slots: Vec::new(),
            recorded,
            videos,
            left_codes,
            lifts_limit,
        })
    }

    /// Gives each track its slot when asset groups aren't served at runtime; the slots are few.
    pub fn take_slots(&mut self, planner: &Planner, exe_dir: Option<&Path>, loader: bool) -> Result<()> {
        let natural = planner.route(Kind::Group) == Route::Runtime;
        if !natural && self.kept.len() > SLOTS.len() {
            if !loader {
                return Err(Error::Other(loader_missing(exe_dir)));
            }
            return Err(Error::Map(format!(
                "at most {} tracks can be enabled at once",
                SLOTS.len()
            )));
        }
        self.slots = (0..self.kept.len())
            .map(|i| (!natural).then(|| SLOTS[i]))
            .collect();
        Ok(())
    }

    pub fn left_codes(&self) -> Vec<&str> {
        self.left_codes.iter().map(String::as_str).collect()
    }

    pub fn is_empty(&self) -> bool {
        self.kept.is_empty()
    }

    pub fn hash(&self, hash: &mut BuildHash, game: &std::path::Path) -> Result<()> {
        hash.update(crate::activation::db::REGISTRY_JSON);
        if self.lifts_limit {
            hash.update("track limit lifted");
        }
        for (dir, pkg, _) in &self.kept {
            hash.json(pkg);
            let erp = dir.join(&pkg.erp);
            let meta = std::fs::metadata(&erp).map_err(io_err(&erp))?;
            hash.update(format!("{}|{:?}", meta.len(), meta.modified().ok()));
        }
        if super::broadcast::requested(&self.videos) {
            hash.stamp("race broadcasts", &game.join("game.dat"));
        }
        for v in &self.videos {
            hash.update(format!("broadcast {} {} {};", v.id, v.code, v.broadcast_intro));
        }
        for p in self.videos.iter().flat_map(|v| &v.placed) {
            let meta = std::fs::metadata(&p.source).map_err(io_err(&p.source))?;
            hash.update(format!(
                "video {}|{}|{}|{:?}|{:?}",
                p.game_path,
                p.source.display(),
                meta.len(),
                meta.modified().ok(),
                p.seconds
            ));
        }
        Ok(())
    }

    /// The kept tracks that ship menu pictures, each with the asset group it loads in.
    pub fn ui_maps(&self) -> Vec<MapUi<'_>> {
        self.kept
            .iter()
            .zip(&self.slots)
            .filter(|((_, pkg, _), _)| pkg.ui.is_some())
            .map(|((dir, pkg, _), slot)| MapUi {
                pkg,
                dir,
                asset_group: match slot {
                    Some(slot) => slot_asset_group(slot),
                    None => track_group(&pkg.track_code, &pkg.track_code),
                },
            })
            .collect()
    }
}

/// The tracks each AI team of an addon's own folder ships data for that the game has its own 2025 data for: the
/// pairs the season's pace on an added track is scaled from.
fn season_references(planner: &Planner, run: &Run, ai_teams: &[AiTeam], coarse_pace: bool) -> Vec<SeasonAi> {
    let root = format!("{ASSET_ROOT}/environment_package/tracks/");
    let mut shipped: BTreeMap<(String, String), BTreeMap<String, PathBuf>> = BTreeMap::new();
    for (origin, source, target) in planner.file_puts() {
        let Some(rest) = target.strip_prefix(&root) else {
            continue;
        };
        let parts: Vec<&str> = rest.split('/').collect();
        let [track, "ai", package, team, file] = parts.as_slice() else {
            continue;
        };
        if *file != format!("{team}.erp") {
            continue;
        }
        let Ok(path) = source.resolve(&source_dir(run.store, &origin.addon, source.root)) else {
            continue;
        };
        shipped
            .entry(((*package).to_owned(), (*team).to_owned()))
            .or_default()
            .insert((*track).to_owned(), path);
    }
    let mut originals: BTreeMap<PathBuf, Original> = BTreeMap::new();
    let mut original = |path: PathBuf| {
        let known = originals.entry(path.clone());
        known.or_insert_with(|| Original::new(path)).clone()
    };
    ai_teams
        .iter()
        .filter(|t| t.package != t.from_package)
        .filter_map(|t| {
            let tracks = shipped.get(&(t.package.clone(), t.team.clone()))?;
            let mut against = |package: &str| -> Vec<Reference> {
                tracks
                    .iter()
                    .filter_map(|(track, season)| {
                        let stock: Vec<(String, Original)> = STOCK_TEAMS
                            .iter()
                            .map(|f| {
                                let rel = format!("{root}{track}/ai/{package}/{f}/{f}.erp");
                                ((*f).to_owned(), run.original(&rel))
                            })
                            .filter(|(_, p)| p.is_file())
                            .map(|(team, path)| (team, original(path)))
                            .collect();
                        (!stock.is_empty())
                            .then(|| Reference::new(track.clone(), original(season.clone()), stock))
                    })
                    .collect()
            };
            let refs = against(&t.from_package);
            let later = match t.from_package == LATER_AI {
                true => Vec::new(),
                false => against(LATER_AI),
            };
            (!refs.is_empty() || !later.is_empty()).then(|| SeasonAi {
                package: t.package.clone(),
                team: t.team.clone(),
                refs,
                later,
                coarse_pace,
            })
        })
        .collect()
}

pub(super) struct SplitLater {
    pub code: String,
    pub main: String,
    pub files: BTreeMap<String, String>,
}

fn edited(planner: &Planner, archive: &str) -> bool {
    let same = |rel: &str| rel.eq_ignore_ascii_case(archive);
    planner
        .erp_ops()
        .iter()
        .any(|op| matches!(&op.op, AssetOp::Erp(e) if reads(e).into_iter().chain(writes(e)).any(same)))
        || planner.file_puts().any(|(_, _, target)| same(target))
}

/// Whether `addon` is the track's own or requires it, so its changes to the AI data are made for the track.
fn made_for(addons: &BTreeMap<String, AddonManifest>, addon: &str, track: &str) -> bool {
    addon == track
        || addons
            .get(addon)
            .is_some_and(|m| m.requires.iter().any(|r| r.id == track))
}

/// A track in a stock track's place keeps its own AI data for each team the game ships a file for: a
/// change to that stock file by an addon not made for the track describes the stock layout.
pub(super) fn keep_track_ai(
    built: &mut Built,
    planner: &mut Planner,
    code: &str,
    files: &BTreeMap<String, String>,
    track: &str,
    addons: &BTreeMap<String, AddonManifest>,
    stock: impl Fn(&str) -> bool,
) {
    let name = |id: &str| addons.get(id).map_or_else(|| id.to_owned(), |m| m.name.clone());
    for (folder, rel) in files.iter().filter(|(_, rel)| stock(rel)) {
        let team = folder.rsplit('/').next().unwrap_or(folder);
        for addon in planner.drop_archive_edits(rel, |id| made_for(addons, id, track)) {
            built.warnings.push(format!(
                "{}: its change to the AI data of {team} is left out at {code}; {} replaces that stock \
                 track and its own AI data is used",
                name(&addon),
                name(track)
            ));
        }
    }
}

pub(super) fn split_into_plan(
    built: &mut Built,
    planner: &mut Planner,
    store: &Store,
    game: &Game,
    track: &SplitLater,
) -> Result<()> {
    let source = built
        .plan
        .added
        .iter()
        .chain(&built.plan.data)
        .find(|(rel, _)| rel.eq_ignore_ascii_case(&track.main))
        .map(|(rel, src)| (rel.clone(), src.clone()));
    let Some((main, source)) = source else {
        return Ok(());
    };
    let out = built.overlay.join("track-ai");
    let written = split_archive(&source, &track.code, &track.files, &out, &track.main)?;
    let mut empty = 0;
    for rel in track.files.values().filter(|rel| !written.contains(rel)) {
        planner.retarget_groups(rel, &track.main);
        empty += 1;
    }
    if empty > 0 {
        built.lines.push(format!(
            "{}: {empty} team AI folder(s) have no data after the addons' changes; their groups load {}",
            track.code, track.main
        ));
    }
    if written.is_empty() {
        return Ok(());
    }
    match built.plan.added.get_mut(&main) {
        Some(src) => *src = out.join(&track.main),
        None => {
            built.plan.data.insert(main, out.join(&track.main));
        }
    }
    if source.starts_with(&built.overlay) {
        std::fs::remove_file(&source).map_err(io_err(&source))?;
    }
    for rel in written {
        if built.plan.data.contains_key(&rel) {
            continue;
        }
        let src = out.join(&rel);
        if game.dir.join(&rel).is_file() && !left_over(store, game, &rel) {
            built.replace(rel, src)?;
        } else if built.plan.added.insert(rel.clone(), src).is_some() {
            return Err(Error::Map(format!("{rel} is placed by two tracks")));
        }
    }
    Ok(())
}

impl Pipeline<'_, '_> {
    pub(super) fn split_track_archives(&mut self) -> Result<()> {
        for track in std::mem::take(&mut self.split_later) {
            let (built, planner) = (&mut self.built, &mut self.planner);
            split_into_plan(built, planner, self.run.store, self.run.game, &track)?;
        }
        Ok(())
    }

    /// Places each kept track's archive, world files and the AI data the added AI teams borrow in the plan,
    /// and registers its asset groups.
    pub(super) fn place_tracks(&mut self, tracks: &Tracks, places: &TrackPlaces) -> Result<()> {
        let (run, planner, built, caches) = (self.run, &mut self.planner, &mut self.built, &mut self.caches);
        let split_later = &mut self.split_later;
        let (store, game) = (run.store, run.game);
        let packer = &run.eager_packer();
        let core = loader_dir().is_some();
        let coarse_pace = crate::activation::season_ai::coarse::wanted(&store.config().launch.env);
        let season_ai = &season_references(planner, &run, &places.ai_teams, coarse_pace);
        let placing = Placing {
            data: &store.root,
            game: &game.dir,
            checking: run.checking,
            season_ai,
            mend_tiles: crate::activation::tile_mend::wanted(&store.config().launch.env),
            packer,
            #[cfg(test)]
            starts: STARTS.with_borrow(Clone::clone),
        };
        let mut height_tiles = None;
        let to_place: Vec<(ToPlace, FromPlan)> = tracks
            .kept
            .iter()
            .zip(&tracks.slots)
            .map(|(kept, slot)| {
                let track = ToPlace::new(run, kept, *slot);
                let from_plan = track.look_up(run, planner, places);
                (track, from_plan)
            })
            .collect();
        for ((track, before), ready) in to_place.iter().zip(placing.all(&to_place)) {
            let (pkg, origin, slot, main) = (track.pkg, track.origin, track.slot, &track.main);
            #[cfg(test)]
            super::tests::told_tracks::count(|work| work.placed += 1);
            // A track before this one can have changed what the planner says of it.
            let now = track.look_up(run, planner, places);
            let ready = match ready.filter(|_| now == *before) {
                Some(ready) => ready?,
                None => placing.one(track, &now)?,
            };
            let (cars, split_ai) = (now.cars, now.split_ai);
            height_tiles = height_tiles.max(track_height_tiles(pkg, ready.tiles, core, built));
            let mut placement = ready.placement;
            caches.push(placement.dir.clone());
            if track.replaces_stock {
                let (code, files) = (&pkg.track_code, &placement.ai_files);
                keep_track_ai(built, planner, code, files, &origin.addon, run.addons, |rel| {
                    is_stock(run, rel)
                });
            }
            if !split_ai {
                for rel in placement.ai_files.values() {
                    planner.retarget_archive_edits(rel, main);
                }
            }
            let at = match slot {
                Some(slot) => format!("slot {slot}"),
                None => placement.archive.clone(),
            };
            built.lines.push(format!(
                "{}: track archive goes in {at}; {} texture(s) use its own mip files",
                pkg.track_code, placement.mips
            ));
            if !placement.groups.is_empty() {
                built.lines.push(format!(
                    "{}: {} asset group(s) registered in game",
                    pkg.track_code,
                    placement.groups.len()
                ));
            }
            if !placement.ai_files.is_empty() {
                built.lines.push(format!(
                    "{}: {} team AI folder(s) go in archives of their own",
                    pkg.track_code,
                    placement.ai_files.len()
                ));
                if !split_ai {
                    split_later.push(SplitLater {
                        code: pkg.track_code.clone(),
                        main: main.clone(),
                        files: placement.ai_files.clone(),
                    });
                }
            }
            for group in std::mem::take(&mut placement.groups) {
                let erp = group_erp(&placement.ai_files, &placement.archive, &group).to_owned();
                planner.push(Op {
                    op: AssetOp::Group(GroupOp::Register {
                        group,
                        erp: Some(erp),
                        erps: Vec::new(),
                        deps: Vec::new(),
                        template: None,
                    }),
                    origin: origin.clone(),
                });
            }
            if let Some(g) = &placement.grid {
                built.lines.push(format!(
                    "{}: world extended from {} to {} grid slots, {} to {} garages and {} to {} pit boxes for {cars} cars",
                    pkg.track_code,
                    g.before.grid_slots,
                    g.after.grid_slots,
                    g.before.garages,
                    g.after.garages,
                    g.before.pit_boxes,
                    g.after.pit_boxes
                ));
            }
            for (alias, to) in &placement.aliases {
                built
                    .lines
                    .push(format!("{}: world {alias} stands in with {to}", pkg.track_code));
            }
            for line in ai_alias_lines(&placement.ai_aliases) {
                built.lines.push(format!("{}: {line}", pkg.track_code));
            }
            for line in ai_scaled_lines(&placement.ai_scaled) {
                built.lines.push(format!("{}: {line}", pkg.track_code));
            }
            for team in placement
                .ai_aliases
                .keys()
                .filter(|t| !placement.ai_scaled.contains_key(*t))
                .filter(|t| {
                    season_ai
                        .iter()
                        .any(|s| format!("{}/{}", s.package, s.team) == **t)
                })
            {
                built.warnings.push(format!(
                    "{}: AI data for {team} keeps the 2025 pace: no track the season ships AI data for has the same downforce level \
                     and a 2025 or 2026 original to compare with",
                    pkg.track_code
                ));
            }
            if !placement.repaired.is_empty() {
                built.lines.push(format!(
                    "{}: {}",
                    pkg.track_code,
                    crate::erp::repaired_note(pkg.display_name(), &placement.repaired)
                ));
            }
            if !placement.spaced.is_empty() {
                built.lines.push(format!(
                    "{}: {}",
                    pkg.track_code,
                    crate::activation::ailine::fixed_note(pkg.display_name(), &placement.spaced)
                ));
            }
            if !placement.mended.is_empty() {
                built.lines.push(format!(
                    "{}: {}",
                    pkg.track_code,
                    crate::activation::tile_mend::note(pkg.display_name(), &placement.mended)
                ));
            }
            built
                .warnings
                .extend(placement.notes.iter().map(|n| format!("{}: {n}", pkg.track_code)));
            if let Some(lap) = placement.lap_metres {
                built.warnings.extend(
                    crate::activation::limits::manifest_hints(pkg, lap, &places.lengths)
                        .into_iter()
                        .map(|n| format!("{}: {n}", pkg.track_code)),
                );
            }
            let (left, replaced): (Vec<_>, Vec<_>) = placement
                .replaced
                .into_iter()
                .partition(|(rel, _)| left_over(store, game, rel));
            for (rel, src) in replaced {
                built.replace(rel, src)?;
            }
            for (rel, src) in placement.added.into_iter().chain(left) {
                if built.plan.added.insert(rel.clone(), src).is_some() {
                    return Err(Error::Map(format!("{rel} is placed by two tracks")));
                }
            }
        }
        if core {
            self.runtime.assets.trackinfo_tiles = height_tiles;
            self.runtime.assets.track_limit = tracks.lifts_limit.then_some(crate::row_ids::TRACK_STAT_MAX);
        }
        for v in &tracks.videos {
            for p in &v.placed {
                if built
                    .plan
                    .added
                    .insert(p.game_path.clone(), p.source.clone())
                    .is_some()
                {
                    return Err(Error::Map(format!("{} is placed by two tracks", p.game_path)));
                }
                built.lines.push(format!(
                    "{}: {} {} ({}) goes in {}",
                    v.code,
                    p.slot.label(),
                    p.source.display(),
                    p.named_by,
                    p.game_path
                ));
            }
            if let Some(value) = &v.value {
                built
                    .lines
                    .push(format!("{}: its TrackVideo row will hold {value}", v.code));
            }
        }
        Ok(())
    }
}

/// Whether `rel` is one of the game's own files.
pub(super) fn is_stock(run: Run, rel: &str) -> bool {
    run.game.dir.join(rel).is_file() && !left_over(run.store, run.game, rel)
}

/// A kept track to place.
struct ToPlace<'a> {
    dir: &'a Path,
    pkg: &'a TrackPackage,
    origin: &'a Origin,
    slot: Option<&'static str>,
    slot_original: Option<PathBuf>,
    main: String,
    replaces_stock: bool,
}

/// What the plan says of a track to place, which registering the tracks before it can change: an addon's change
/// left out at one track may have read another's archive.
#[derive(PartialEq)]
struct FromPlan {
    worlds: Vec<LayerWorld>,
    cars: u32,
    ai_teams: Vec<AiTeam>,
    split_ai: bool,
    shared_ai: BTreeSet<String>,
    ai_copies: Vec<AiCopy>,
    stock_lines: BTreeMap<String, PathBuf>,
}

impl<'a> ToPlace<'a> {
    fn new(
        run: Run,
        (dir, pkg, origin): &'a (PathBuf, TrackPackage, Origin),
        slot: Option<&'static str>,
    ) -> Self {
        Self {
            dir,
            pkg,
            origin,
            slot,
            slot_original: slot.map(|s| run.original(&slot_file(s))),
            main: track_file(&pkg.track_code),
            replaces_stock: slot.is_none() && is_stock(run, &stock_track_file(&pkg.track_code)),
        }
    }

    fn look_up(&self, run: Run, planner: &Planner, places: &TrackPlaces) -> FromPlan {
        let code = &self.pkg.track_code;
        let registered = |group: String| planner.last_writer(&[Target::Group(group)]).is_some();
        let worlds = missing_worlds(&places.worlds, code, |group| registered(group.to_owned()));
        let ai_teams: Vec<AiTeam> = places
            .ai_teams
            .iter()
            .filter(|t| !registered(t.group(code)))
            .cloned()
            .collect();
        let root = ai_root(code);
        FromPlan {
            cars: room_for(&worlds, places.grid),
            worlds,
            ai_copies: planner
                .game_copies()
                .filter(|(from, _, name)| relative_inside(from) && name.starts_with(&root))
                .map(|(from, resource, name)| AiCopy {
                    archive: run.original(from),
                    resource: resource.to_owned(),
                    name: name.to_owned(),
                })
                .collect(),
            stock_lines: ai_teams
                .iter()
                .flat_map(|t| [Some(t.from.as_str()), t.or.as_deref()])
                .flatten()
                .chain(STOCK_TEAMS.iter().copied())
                .chain([STAND_IN_TEAM])
                .filter(|team| safe_component(team))
                .map(|team| (team.to_owned(), run.original(&stock_line_archive(team))))
                .filter(|(_, path)| path.is_file())
                .collect(),
            ai_teams,
            split_ai: self.slot.is_none() && !edited(planner, &self.main),
            shared_ai: shared_ai(
                code,
                planner.registered_groups(),
                planner
                    .file_puts()
                    .filter(|(by, _, target)| {
                        !(self.replaces_stock && is_stock(run, target))
                            || made_for(run.addons, &by.addon, &self.origin.addon)
                    })
                    .map(|(_, _, target)| target),
            ),
        }
    }
}

/// A track placed in the cache, not yet in the plan.
struct Ready {
    tiles: HeightTiles,
    placement: Placement,
}

/// What every track of a build is placed with.
struct Placing<'a> {
    data: &'a Path,
    game: &'a Path,
    checking: bool,
    season_ai: &'a [SeasonAi],
    mend_tiles: bool,
    packer: &'a Packer,
    #[cfg(test)]
    starts: Option<OnStart>,
}

/// The most tracks placed at once. A fourth gained little on an SSD.
const TRACKS_AT_ONCE: usize = 3;

#[cfg(test)]
pub(super) type OnStart = std::sync::Arc<dyn Fn(&str) + Send + Sync>;

#[cfg(test)]
thread_local! {
    /// How many tracks this test thread's builds place at once, whatever the drives say.
    pub(super) static AT_ONCE: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
    /// Called with the code of each track this test thread's builds start to place, on the thread that places it.
    pub(super) static STARTS: std::cell::RefCell<Option<OnStart>> = const { std::cell::RefCell::new(None) };
}

impl Placing<'_> {
    fn cancel(&self) -> Result<()> {
        match self.checking {
            true => Ok(()),
            false => crate::game_folder::busy::check(self.data),
        }
    }

    fn one(&self, track: &ToPlace, from_plan: &FromPlan) -> Result<Ready> {
        let tiles = HeightTiles::read(track.dir, track.pkg)?;
        self.cancel()?;
        let code = &track.pkg.track_code;
        #[cfg(test)]
        if let Some(starts) = &self.starts {
            starts(code);
        }
        let started = std::time::Instant::now();
        let placement = place(
            &PlaceInput {
                pkg: track.pkg,
                dir: track.dir,
                game: self.game,
                slot: track.slot.zip(track.slot_original.as_deref()),
                cars: from_plan.cars,
                worlds: &from_plan.worlds,
                ai_teams: &from_plan.ai_teams,
                season_ai: self.season_ai,
                split_ai: from_plan.split_ai,
                shared_ai: &from_plan.shared_ai,
                ai_copies: &from_plan.ai_copies,
                stock_lines: &from_plan.stock_lines,
                mend_tiles: self.mend_tiles,
                cancel: &|| self.cancel(),
            },
            &self.data.join("cache").join(crate::cache::MAPS_DIR).join(code),
            self.packer,
        )?;
        crate::diagnostics::phases::note(format!(
            "track {code}: placed in {} ms with {} AI stand-in(s), {} at season pace",
            started.elapsed().as_millis(),
            placement.ai_aliases.len(),
            placement.ai_scaled.len()
        ));
        Ok(Ready { tiles, placement })
    }

    /// Each of `tracks` placed, several at once. Those after one that failed may be left out, since the build ends
    /// with the first error in the tracks' order.
    fn all(&self, tracks: &[(ToPlace, FromPlan)]) -> Vec<Option<Result<Ready>>> {
        const STEP: &str = "building the added tracks";
        let count = tracks.len();
        match tracks {
            [] => return Vec::new(),
            [(only, _)] => crate::now_doing(format!(
                "building the added track {} (1 of 1)",
                only.pkg.track_code
            )),
            _ => {
                crate::now_doing(STEP);
                crate::now_counting(STEP, 0, count);
            }
        }
        let (failed, done) = (AtomicUsize::new(usize::MAX), Mutex::new(0));
        let numbered: Vec<_> = tracks.iter().enumerate().collect();
        let out = crate::parallel::in_parallel(&numbered, self.at_once(tracks), |(n, (track, from_plan))| {
            if *n > failed.load(Ordering::Relaxed) {
                return None;
            }
            let ready = self.one(track, from_plan);
            if ready.is_err() {
                failed.fetch_min(*n, Ordering::Relaxed);
            }
            if count > 1 {
                // Told under the lock, so the count shown never goes back.
                let mut done = done.lock().unwrap_or_else(|e| e.into_inner());
                *done += 1;
                crate::now_counting(STEP, *done, count);
            }
            Some(ready)
        });
        crate::counted_all();
        out
    }

    /// How many tracks are placed at once: each takes about a core, and reads and writes hundreds of megabytes, which
    /// a hard disk is slower at for several.
    fn at_once(&self, tracks: &[(ToPlace, FromPlan)]) -> usize {
        #[cfg(test)]
        if let Some(n) = AT_ONCE.get() {
            return n;
        }
        let maps = self.data.join("cache").join(crate::cache::MAPS_DIR);
        let dirs = tracks.iter().map(|(track, _)| track.dir);
        crate::parallel::readers(dirs.chain([maps.as_path()]))
            .min(swofty_formats::erp::parallelism())
            .min(TRACKS_AT_ONCE)
    }
}

/// What a track says of its height tiles: the block its manifest asks for and the tiles its trackinfobin holds.
struct HeightTiles {
    asked: Option<u32>,
    file: Result<Option<u32>>,
}

impl HeightTiles {
    fn read(dir: &Path, pkg: &TrackPackage) -> Result<Self> {
        use crate::activation::trackinfo::{MANIFEST_KEY, archive_tiles, asked};
        Ok(Self {
            asked: asked(&pkg.track_code, pkg.extra.get(MANIFEST_KEY))?,
            file: archive_tiles(&dir.join(&pkg.erp)),
        })
    }
}

/// The TrackInformationSystem height-tile block a track needs ([`crate::activation::trackinfo`]), with a build line
/// saying why. Without the in-game core nothing can make room, so a track past the game's block gets a warning instead.
fn track_height_tiles(pkg: &TrackPackage, tiles: HeightTiles, core: bool, built: &mut Built) -> Option<u32> {
    use crate::activation::trackinfo::{self, MANIFEST_KEY, MAX_TILES, STOCK_TILES};
    let code = &pkg.track_code;
    let file = match tiles.file {
        Ok(n) => n,
        Err(e) => {
            built.warnings.push(format!(
                "{code}: its trackinfobin could not be read ({e}); its height tiles keep the game's block"
            ));
            None
        }
    };
    let over = file.filter(|n| *n > STOCK_TILES);
    if !core {
        if let Some(n) = over {
            built.warnings.push(format!(
                "{code}: its trackinfobin holds {n} height tiles, more than the game's {STOCK_TILES}; without the in-game core \
                 the game ends a session there with 'Ne heap error 0x16 in heap TRACK_INFO'"
            ));
        }
        return None;
    }
    let block = trackinfo::needed(file, tiles.asked)?;
    built.lines.push(match over {
        Some(n) => format!(
            "{code}: its trackinfobin holds {n} height tiles, more than the game's {STOCK_TILES}; the core makes the \
             height-tile block {block} tiles"
        ),
        None => format!("{code}: {MANIFEST_KEY} asks for {block} height tiles; the core makes the height-tile block that size"),
    });
    if let Some(n) = over.filter(|n| *n > MAX_TILES) {
        built.warnings.push(format!(
            "{code}: its trackinfobin holds {n} height tiles and the core's block holds at most {MAX_TILES}; the tiles past \
             {MAX_TILES} are left out and their cells read wrong heights"
        ));
    }
    Some(block)
}

/// The menu UI lists the build makes a track record's pictures for: its rows come from the core
/// at boot, so the core points their `TrackTextures` at those pictures from the facts file.
pub(super) fn record_ui_lists(
    ui_maps: &[MapUi],
    tracks: &Tracks,
    resolve: &dyn Fn(&str) -> PathBuf,
    warnings: &mut Vec<String>,
) -> crate::activation::ui::Lists {
    let codes: BTreeSet<&str> = tracks
        .kept
        .iter()
        .filter(|(_, _, o)| tracks.recorded.contains(&o.addon))
        .map(|(_, p, _)| p.track_code.as_str())
        .collect();
    let maps: Vec<MapUi> = ui_maps
        .iter()
        .filter(|m| codes.contains(m.pkg.track_code.as_str()))
        .map(|m| MapUi {
            pkg: m.pkg,
            dir: m.dir,
            asset_group: m.asset_group.clone(),
        })
        .collect();
    if maps.is_empty() {
        return Default::default();
    }
    match plan_lists(&maps, resolve) {
        Ok((lists, _)) => lists,
        Err(e) => {
            warnings.push(format!(
                "tracks: the record tracks' menu pictures can't be planned: {e}"
            ));
            Default::default()
        }
    }
}

/// Writes `$DATA/registry/track-facts.json` and `older-tracks.json` for a build of a profile with
/// addons. A file that can't be written is a warning; the build stands.
pub(super) fn track_files(
    store: &Store,
    game: &Game,
    built: &mut Built,
    tracks: &Tracks,
    record_ui: &crate::activation::ui::Lists,
) {
    let (slots, recorded) = (&tracks.slots, &tracks.recorded);
    if built.plan.is_vanilla() {
        return;
    }
    let file = |rel: &str| {
        built
            .plan
            .data
            .get(rel)
            .or_else(|| built.plan.added.get(rel))
            .cloned()
            .unwrap_or_else(|| original(&store.root, game, rel))
    };
    let placed_archive = |code: &str, slot: Option<&str>| match slot {
        Some(s) => slot_file(s),
        None => crate::activation::place::track_file(code),
    };
    let added: Vec<crate::activation::facts::Added> = tracks
        .kept
        .iter()
        .zip(slots)
        .map(|((dir, pkg, origin), slot)| crate::activation::facts::Added {
            code: pkg.track_code.clone(),
            shipped: dir.join(&pkg.erp),
            placed: file(&placed_archive(&pkg.track_code, *slot)),
            base: recorded
                .contains(&origin.addon)
                .then(|| pkg.activation.base_track().map(str::to_owned))
                .flatten(),
            ui_lists: match recorded.contains(&origin.addon) {
                true => record_ui
                    .get(&pkg.track_code)
                    .map(|l| l.iter().cloned().collect())
                    .unwrap_or_default(),
                false => Vec::new(),
            },
            video: tracks
                .videos
                .iter()
                .find(|v| v.code == pkg.track_code)
                .and_then(|v| v.value.clone()),
        })
        .collect();
    let scan = crate::activation::facts::Scan {
        profile: &built.plan.profile,
        db: file(GVDB),
        game: &game.dir,
        file: &file,
        placed: built
            .plan
            .data
            .keys()
            .chain(built.plan.added.keys())
            .cloned()
            .collect(),
        added,
        edits: built
            .plan
            .loader
            .get(crate::content::runtime_assets::ASSETS_FILE)
            .cloned(),
    };
    let mut warnings = Vec::new();
    let facts = crate::diagnostics::phases::time_part("build.track_facts", || {
        crate::activation::facts::write(&store.root, &scan, &mut warnings)
    });
    if let Err(e) = facts {
        warnings.push(format!(
            "tracks: {} could not be written: {e}",
            crate::activation::facts::FILE
        ));
    }
    let older: Vec<(&str, &TrackPackage)> = tracks
        .kept
        .iter()
        .filter(|(_, _, o)| !recorded.contains(&o.addon))
        .map(|(_, pkg, o)| (o.addon.as_str(), pkg))
        .collect();
    let written = crate::tracks::write_older(
        &store.root,
        &built.plan.profile,
        &older,
        &original(&store.root, game, GVDB),
        &file(GVDB),
    );
    if let Err(e) = written {
        warnings.push(format!(
            "tracks: {} could not be written: {e}",
            crate::tracks::OLDER_FILE
        ));
    }
    built.warnings.extend(warnings);
}

/// A file an earlier session created that still holds exactly what it wrote
/// is a leftover to clear, not a game file to replace.
pub(super) fn left_over(store: &Store, game: &Game, rel: &str) -> bool {
    let Ok(placed) = Placed::load(&store.root) else {
        return false;
    };
    let Some(p) = placed.get(rel).filter(|p| !p.replaced) else {
        return false;
    };
    let stock = Baseline::load_or_new(&store.root, &game.identity).is_ok_and(|b| b.files.contains_key(rel));
    !stock && sha256_opt(&game.dir.join(rel)).ok().flatten().as_deref() == Some(p.sha256.as_str())
}

impl Pipeline<'_, '_> {
    /// Builds the menu pictures of the kept tracks; the result is the menu resources the build keeps
    /// over an addon's own, by the tracks they belong to.
    pub(super) fn track_menus(&mut self, inputs: &Inputs) -> Result<Kept> {
        let packer = self.run.eager_packer();
        let (run, built, caches) = (self.run, &mut self.built, &mut self.caches);
        let store = run.store;
        let resolve = |rel: &str| run.original(rel);
        let ui_maps = inputs.tracks.ui_maps();
        let mut menu_kept = Kept::new();
        if !ui_maps.is_empty() {
            crate::now_doing("building the added tracks' menus");
            let ui = build_ui(&ui_maps, &resolve, &store.root.join("cache/menus"), &packer)?;
            caches.push(ui.dir.clone());
            menu_kept = ui.kept;
            built
                .warnings
                .extend(ui.notes.iter().map(|n| format!("menus: {n}")));
            for (code, lists) in &ui.lists {
                built.lines.push(format!(
                    "{code}: menu pictures in {} list(s), minimap and track-select scenes",
                    lists.len()
                ));
            }
            for (rel, src) in ui.replaced {
                built.replace(rel, src)?;
            }
        }
        Ok(menu_kept)
    }
}
