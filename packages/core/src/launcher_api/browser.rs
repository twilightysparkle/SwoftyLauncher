//! Which installed add-ons may use friends: only the Addon Browser's own downloads, as they were installed.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::addons::files::{SinceInstall, since_install};
use crate::catalog::{self, Feed};
use crate::game::GameId;
use crate::games::f1_manager_24::addons::Store as ManagerStore;
use crate::manifest::AddonManifest;
use crate::online::multiplayer::matching::is_listed;
use crate::store::{Store, replaced};

/// One file's path, size, time of change and, on Linux, the time its content or name was last changed by anyone.
type Stamp = (PathBuf, u64, Option<SystemTime>, i64);

/// What a look at one add-on found. The files are read in full only when their list, a size or a time is another than at
/// the look before.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Looked {
    files: Vec<Stamp>,
    /// F1 25's copy holds the files its install wrote.
    unchanged: bool,
    /// The sum of F1 Manager 2024's copy.
    sum: Option<String>,
    /// Every installed copy is a download the Addon Browser lists, with the files it came with.
    pub listed: bool,
}

/// Looks whether the add-on `id` is the Addon Browser's. The listing is the one the launcher last saved, so this needs no
/// network; the files of an add-on it doesn't list are not looked at. None when files have to be read and `may_read` is
/// false. Keep it off the UI thread.
pub fn look(root: &Path, id: &str, before: Option<&Looked>, may_read: bool) -> Option<Looked> {
    if !crate::games::store::valid_id(id) {
        return Some(Looked::default());
    }
    let store = Store::new(root);
    let manager = ManagerStore::new(root);
    let f1_25_dir = store.addon_dir(id);
    let manager_dir = manager.addons_dir().join(id);
    let game = GameId::F1Manager24.id();
    let feed = Feed::game(game, manager.catalog_path());
    let installed = (f1_25_dir.is_dir(), manager_dir.is_dir());
    let sum_listed = installed
        .1
        .then(|| replaced::listed_sum(root, game, id, &feed))
        .flatten();
    let lists = installed != (false, false)
        && (!installed.0 || f1_25_lists(root, &store, id))
        && (!installed.1 || sum_listed.is_some());
    if !lists {
        return Some(Looked {
            listed: false,
            ..before.cloned().unwrap_or_default()
        });
    }
    let mut files = Vec::new();
    stamps(&f1_25_dir, &mut files);
    stamps(&manager_dir, &mut files);
    files.sort();
    let mut looked = match before.filter(|b| b.files == files) {
        Some(before) => before.clone(),
        None if !may_read => return None,
        None => Looked {
            unchanged: installed.0 && since_install(&f1_25_dir) == SinceInstall::Unchanged,
            sum: installed.1.then(|| replaced::sum(&manager_dir)).flatten(),
            files,
            listed: false,
        },
    };
    looked.listed = (!installed.0 || looked.unchanged) && (!installed.1 || looked.sum == sum_listed);
    Some(looked)
}

fn f1_25_lists(root: &Path, store: &Store, id: &str) -> bool {
    AddonManifest::load(&store.addon_dir(id)).is_ok_and(|m| {
        m.id == id
            && catalog::cached(root)
                .is_some_and(|all| is_listed(&all, &m, catalog::installed_from(store, &m).as_deref()))
    })
}

fn stamps(dir: &Path, out: &mut Vec<Stamp>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        match entry.metadata() {
            Ok(m) if m.is_dir() => stamps(&path, out),
            Ok(m) => out.push((path, m.len(), m.modified().ok(), changed(&m))),
            // Never equal to what the next look finds once it can be read.
            Err(_) => out.push((path, u64::MAX, None, 0)),
        }
    }
}

#[cfg(unix)]
fn changed(m: &std::fs::Metadata) -> i64 {
    use std::os::unix::fs::MetadataExt;
    m.ctime().wrapping_mul(1_000_000_000).wrapping_add(m.ctime_nsec())
}

#[cfg(not(unix))]
fn changed(_: &std::fs::Metadata) -> i64 {
    0
}
