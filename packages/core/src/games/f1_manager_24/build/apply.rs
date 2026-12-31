//! Appliers: what turns the build-time registries' records into files. Each one takes the records of its registry
//! that won and adds to [`Out`]: database changes, packages for the generated container, UI files and runtime
//! records (such as the `string` and `image` records of a custom track). The `db` registry's applier runs last, on
//! every applier's database changes and then the `db` records.

use std::path::Path;

use super::addons::OnAddon;
use super::container::{Package, Set};
use super::records::{Dropped, Record, Resolved};
use super::stock::Stock;
use crate::games::f1_manager_24::volta::Named;

/// What an applier reads.
pub struct Ctx<'a> {
    pub stock: &'a dyn Stock,
    pub on: &'a [OnAddon],
    pub resolved: &'a Resolved,
    /// A folder of the build's own for files while they are made; kept between builds, cleared by nobody.
    pub work: &'a Path,
    /// The culture the game's text shows in, when it isn't English.
    pub culture: Option<&'a str>,
    /// Why tracks with an id of their own can't be in this build ([`super::super::native::own_ids_off`]); they are
    /// left out.
    pub own_ids_off: Option<&'a str>,
}

/// What appliers add to a build.
#[derive(Debug, Default)]
pub struct Out {
    /// Changes to the game database, run before the `db` records.
    pub db: Vec<Named>,
    pub packages: Vec<Package>,
    /// Containers of their own beside the generated one, each placed with an empty companion pak.
    pub sets: Vec<Set>,
    /// Files for the generated pak, by path under `/Game/UIGameface/`.
    pub ui: Vec<(String, Vec<u8>)>,
    /// Other files for the generated pak, by path below its mount root (`F1Manager24/Content/...`), each over the
    /// game's own file at that path, such as movies.
    pub files: Vec<(String, Vec<u8>)>,
    /// Runtime records for `swofty/registry.json`, after the addons' own.
    pub records: Vec<Record>,
    pub lines: Vec<String>,
    pub warnings: Vec<String>,
    /// The records left out that Play won't start the game without, which are warnings too.
    pub dropped: Vec<Dropped>,
    /// The tracks built past the game's stock ids that only Swofty Std native's `track.slots` makes known, as their
    /// `ERaceTrack` name (without the `ERaceTrack::`), id and the stock track they are built from.
    pub track_slots: Vec<(String, u32, u32)>,
    /// Own ids the game must be able to read without the track: set by the build before the appliers run, as
    /// [`Source::standins`](super::addons::Source::standins) found them.
    pub standins: Vec<StandIn>,
    /// The stand-ins the tracks applier gave entries to, as `track_slots` lists its names: name, id, base.
    pub standin_slots: Vec<(String, u32, u32)>,
    /// The tracks built past the game's stock ids, for `plugins.json`.
    pub added: Vec<crate::games::f1_manager_24::plugins::AddedTrack>,
}

/// An own track id the game has to know although no addon on builds it: an installed addon's track while the addon is
/// off, or a track a save races that no installed addon has. Its data entries are its base track's copies, with no
/// level of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StandIn {
    pub id: u32,
    /// The track's name, or `<id> (not installed)`.
    pub name: String,
    /// The stock track (`ERaceTrack` id) its entries copy.
    pub base: u32,
    /// The installed addon that has the track, by id and name; none for a track no addon has.
    pub addon: Option<(String, String)>,
}

impl Out {
    /// Notes `text` about a record of `addon` left out, which Play won't start the game without.
    pub fn left_out(&mut self, addon: &str, text: String) {
        self.dropped.push(Dropped::of(addon, text.clone()));
        self.warnings.push(text);
    }
}

pub trait Applier {
    /// The registry whose records it takes.
    fn registry(&self) -> &'static str;
    /// Adds what `records` make to `out`; it runs with none too. A record it can't use is a warning, never an error.
    fn apply(&self, records: &[Record], cx: &Ctx, out: &mut Out);
}

/// The appliers of the build-time registries other than `db`, in the order they run.
pub fn appliers() -> Vec<Box<dyn Applier>> {
    vec![
        Box::new(crate::games::f1_manager_24::tracks::Tracks),
        Box::new(crate::games::f1_manager_24::movies::Movies),
        Box::new(crate::games::f1_manager_24::car_data::CarData),
        Box::new(super::wheels::Wheels),
    ]
}
