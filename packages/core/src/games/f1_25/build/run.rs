use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use swofty_formats::erp::Packer;

use crate::Error;
use crate::Result;
use crate::addons::build_tracks::BuildTracks;
use crate::addons::settings::OnAddons;
use crate::asset::{Origin, Root};
use crate::game_folder::busy::CancelWatch;
use crate::install::Game;
use crate::manifest::AddonManifest;
use crate::planner::Planner;
use crate::profile::Profile;
use crate::store::Store;

/// What one build of a profile reads, the same for every stage of it.
#[derive(Clone, Copy)]
pub(super) struct Run<'a> {
    pub store: &'a Store,
    pub game: &'a Game,
    pub profile: &'a str,
    /// A check plans the build without keeping anything a later build depends on.
    pub checking: bool,
    pub cancelled: &'a CancelWatch,
    /// When this pass of the build began: the files written since are flushed before the build is recorded.
    pub started: std::time::SystemTime,
    pub addons: &'a BTreeMap<String, AddonManifest>,
    /// The addons on, in load order.
    pub order: &'a [String],
    pub settings: &'a Profile,
    pub on: &'a OnAddons,
    /// The build's packer: it reuses the frames earlier builds compressed into the store's cache, and leaves
    /// the archive build's compression to each archive's write.
    pub packer: &'a Packer,
    /// What the build hooks are told about the profile's tracks.
    pub tracks: &'a Arc<BuildTracks>,
    /// The imported mods whose database ops this build leaves out, each with the entrants they left without a row.
    pub left_out_db: &'a BTreeMap<String, Vec<String>>,
}

impl<'a> Run<'a> {
    /// The build's packer compressing as it goes, for the archives written straight to disk instead of
    /// through the archive build.
    pub fn eager_packer(&self) -> Packer {
        self.packer.clone().deferring(false)
    }

    /// Whether an importer made the addon `id` from a mod's files; a DB Editor package names no file.
    pub fn imported(&self, id: &str) -> bool {
        let origin = self.addons.get(id).and_then(|m| m.origin.as_ref());
        origin.is_some_and(|o| o.file.is_some())
    }

    /// `e` with the imported mods whose database ops this build leaves out: another addon may need their rows.
    pub fn without_left_out(&self, e: Error) -> Error {
        if self.left_out_db.is_empty() {
            return e;
        }
        let names: Vec<&str> = self
            .left_out_db
            .keys()
            .map(|id| self.addons.get(id).map_or(id.as_str(), |m| m.name.as_str()))
            .collect();
        Error::Resolve(format!(
            "{e}. The database changes of {} are left out of this build because they break the game's line-ups; an \
             addon that needs them can't work",
            names.join(", ")
        ))
    }

    /// Where `origin`'s addon comes in the load order; an addon outside it comes last.
    pub fn rank(&self, origin: &Origin) -> usize {
        self.order
            .iter()
            .position(|id| *id == origin.addon)
            .unwrap_or(usize::MAX)
    }

    /// The addon's display name, or its id when it is not installed.
    pub fn name(&self, id: &str) -> String {
        self.addons
            .get(id)
            .map_or_else(|| id.to_owned(), |m| m.name.clone())
    }

    /// The display name of an origin written as `id` or `id (item)`.
    pub fn origin_name(&self, origin: &str) -> String {
        match origin.split_once(" (") {
            Some((id, item)) => match self.addons.get(id) {
                Some(m) => format!("{} ({item}", m.name),
                None => origin.to_owned(),
            },
            None => self.name(origin),
        }
    }

    /// The addon whose database ops last wrote record `key`, by name, or the database itself.
    pub fn writer_name(&self, planner: &Planner, key: u64) -> String {
        planner
            .record_writer(key)
            .map_or_else(|| "database".to_owned(), |id| self.name(id))
    }

    pub fn manifests(&self) -> Vec<&'a AddonManifest> {
        self.order.iter().map(|id| &self.addons[id]).collect()
    }

    pub fn original(&self, rel: &str) -> PathBuf {
        super::original(&self.store.root, self.game, rel)
    }

    pub fn addon_dir(&self, id: &str) -> PathBuf {
        self.store.addon_dir(id)
    }

    pub fn source_dir(&self, addon: &str, root: Root) -> PathBuf {
        super::source_dir(self.store, addon, root)
    }

    /// Stops the build when the player cancelled it; a check never stops.
    pub fn cancel(&self) -> Result<()> {
        match self.checking {
            true => Ok(()),
            false => self.cancelled.check(),
        }
    }
}
