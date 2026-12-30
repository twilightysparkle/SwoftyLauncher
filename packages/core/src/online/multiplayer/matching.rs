//! Matching a host's addons: what the Addon Browser installs, what stops a match, and the profile a game
//! started to play with the host uses. The player's own profiles stay as they are.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use serde_json::Value;

use super::fingerprint::{counted_options, same_copy};
use super::types::{CareerKind, CareerProfile, HostAddon, HostPrint, RoomAddons, SetCandidate, is_companion};
use crate::addons::builtin::CORE_ID;
use crate::addons::files::{SinceInstall, since_install};
use crate::catalog::requires::Event;
use crate::catalog::{self, Addon, Stage};
use crate::game_folder::reading::{ReadWatch, Reading};
use crate::install::Game;
use crate::manifest::{AddonManifest, AddonOption, Binds, Multiplayer};
use crate::profile::{CareerCalendar, Profile};
use crate::store::Store;

/// The profile a game started to play with a host builds; the profile picker leaves it out.
pub const ROOM_PROFILE: &str = "-room";
/// The profile a career room's game plays, built from the career's set on every player's side; its saves are
/// the ones every such career plays on. The profile picker leaves it out.
pub const CAREER_PROFILE: &str = "-career";

pub fn is_room_profile(name: &str) -> bool {
    name == ROOM_PROFILE || name == CAREER_PROFILE
}

/// One installed addon: its version and the Addon Browser download it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Have {
    pub version: semver::Version,
    pub from: Option<String>,
}

/// What this player has to match a host with: the launcher, the game, the installed addons and the Addon
/// Browser's listing.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Own {
    pub launcher: String,
    pub exe_sha256: Option<String>,
    pub game_version: Option<String>,
    pub dlc: Option<bool>,
    pub have: BTreeMap<String, Have>,
    pub catalog: Vec<Addon>,
}

impl Own {
    pub fn read(store: &Store, game: Option<&Game>) -> crate::Result<Own> {
        let have = store
            .addons()?
            .values()
            .map(|m| {
                let from = catalog::installed_from(store, m);
                (
                    m.id.clone(),
                    Have {
                        version: m.version.clone(),
                        from,
                    },
                )
            })
            .collect();
        Ok(Own {
            launcher: crate::updates::release::current_version().to_string(),
            exe_sha256: game.map(|g| g.identity.exe_sha256.clone()),
            game_version: game.and_then(Game::version),
            dlc: None,
            have,
            catalog: catalog::cached(&store.root).unwrap_or_default(),
        })
    }

    /// Whether the host's `game` is another game than this player's: another FileVersion when both sides
    /// know theirs, else another exe. An unknown side never differs.
    fn plays_another_game(&self, game: HostGame<'_>) -> bool {
        match (game.version, self.game_version.as_deref()) {
            (Some(host), Some(mine)) => host != mine,
            _ => matches!(
                (game.exe_sha256, self.exe_sha256.as_deref()),
                (Some(host), Some(mine)) if !host.eq_ignore_ascii_case(mine)
            ),
        }
    }
}

/// The host's game as its fingerprint or its room listing names it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HostGame<'a> {
    pub exe_sha256: Option<&'a str>,
    pub version: Option<&'a str>,
}

/// Why the Addon Browser can't give the host's copy of an addon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unlisted {
    /// The host's copy didn't come from the Addon Browser, or the Addon Browser doesn't list that version.
    NotListed,
    /// The Addon Browser lists that version with other files than the host's copy.
    OtherCopy,
    /// That version needs another Swofty Launcher.
    NeedsLauncher,
}

/// What stops this player from matching the host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Blocker {
    Launcher {
        host: String,
        /// The host's launcher is the older one, so the host is the one who has to update.
        host_older: bool,
    },
    Game,
    Dlc,
    /// The addon the launcher keeps up to date itself, which this player lacks or has at another version.
    Managed {
        name: String,
        version: semver::Version,
        mine: Option<semver::Version>,
    },
    /// A built-in addon the host's launcher has and this one doesn't, at that version.
    Builtin {
        name: String,
        version: semver::Version,
    },
    Addon {
        name: String,
        version: semver::Version,
        why: Unlisted,
    },
}

/// One addon the Addon Browser installs to match the host: the listed version whose download is the host's
/// copy, and the version of the copy it replaces.
#[derive(Debug, Clone, PartialEq)]
pub struct Install {
    pub addon: Addon,
    pub version: catalog::Version,
    pub replaces: Option<semver::Version>,
}

impl Install {
    pub fn name(&self) -> &str {
        &self.addon.name
    }
}

/// What matching the host takes: the installs, and what stops it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plan {
    pub installs: Vec<Install>,
    pub blockers: Vec<Blocker>,
}

impl Plan {
    pub fn bytes(&self) -> u64 {
        self.installs.iter().map(|i| i.version.size).sum()
    }
}

/// The host's addons from a room listing that names their versions; `None` from a server that doesn't.
pub fn listed_addons(addons: &RoomAddons) -> Option<Vec<HostAddon>> {
    if addons.list.is_empty() || addons.list.iter().any(|a| a.version.is_none()) {
        return None;
    }
    addons
        .list
        .iter()
        .map(|a| {
            Some(HostAddon {
                id: a.id.clone(),
                name: a.name.clone(),
                version: semver::Version::parse(a.version.as_deref()?).ok()?,
                registry: a.registry.clone(),
                content: None,
                order: a.order,
                builtin: a.builtin,
            })
        })
        .collect()
}

/// The listed version of `h` whose download is the host's copy.
pub fn listing<'a>(
    catalog: &'a [Addon],
    h: &HostAddon,
    launcher: &semver::Version,
) -> Result<(&'a Addon, &'a catalog::Version), Unlisted> {
    let sha = h.registry.as_deref().ok_or(Unlisted::NotListed)?;
    let addon = catalog.iter().find(|a| a.id == h.id).ok_or(Unlisted::NotListed)?;
    let v = addon
        .listed()
        .into_iter()
        .find(|v| v.version == h.version)
        .ok_or(Unlisted::NotListed)?;
    if !v.sha256.trim().eq_ignore_ascii_case(sha) {
        return Err(Unlisted::OtherCopy);
    }
    if !v.accepts(launcher) {
        return Err(Unlisted::NeedsLauncher);
    }
    Ok((addon, v))
}

/// Whether the host's copy of an addon and this player's hold the same files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Copies {
    Same,
    Differ,
    /// One side didn't name its contents, as launchers and session modules from before it don't, or two imports
    /// of one file or two copies of an addon with a helper program differ ([`same_copy`]).
    Unknown,
}

/// Compares `h` with this player's copy at the same version, whose contents are `mine`
/// ([`AddonPrint::content`](super::fingerprint::AddonPrint::content)). The downloads the copies came from say
/// nothing: the same files packed twice have two checksums, and files can be changed after an install.
pub fn copies(h: &HostAddon, mine: Option<&str>) -> Copies {
    match (h.content.as_deref(), mine) {
        (Some(host), Some(mine)) => match same_copy(host, mine) {
            Some(true) => Copies::Same,
            Some(false) => Copies::Differ,
            None => Copies::Unknown,
        },
        _ => Copies::Unknown,
    }
}

/// How this player's copies of the host's addons compare, by the contents of the ones at the same version.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Compared {
    /// The host's copy holds other files.
    pub differing: Vec<HostAddon>,
    /// It can't be told ([`Copies::Unknown`]), and the copies aren't known to come from one download.
    pub unsure: Vec<HostAddon>,
}

/// Compares the copies of the `host`'s addons in this player's room profile, whose fingerprint is `mine`. An
/// addon the room doesn't compare is in neither fingerprint. A built-in one, and the one the launcher keeps up to
/// date itself, go by their versions.
pub fn compare_copies(host: &[HostAddon], mine: &super::fingerprint::Fingerprint) -> Compared {
    let mut out = Compared::default();
    let installed_by_players = |h: &&HostAddon| !h.builtin && !crate::updates::managed::is_managed(&h.id);
    for h in host.iter().filter(installed_by_players) {
        let Some(a) = mine
            .addons
            .iter()
            .find(|a| a.id == h.id && a.version == h.version)
        else {
            continue;
        };
        let one_download = match (&h.registry, &a.registry) {
            (Some(host), Some(own)) => host.eq_ignore_ascii_case(own),
            _ => false,
        };
        match copies(h, a.content.as_deref()) {
            Copies::Differ => out.differing.push(h.clone()),
            Copies::Unknown if !one_download => out.unsure.push(h.clone()),
            Copies::Unknown | Copies::Same => {}
        }
    }
    out
}

/// What one of the host's addons needs here.
#[derive(Debug, Clone, PartialEq)]
pub enum Need {
    Have,
    Install(Box<Install>),
    Blocked(Blocker),
}

/// What each of the host's `addons` needs, in their order; `launcher` is the host's when known.
pub fn needs(addons: &[HostAddon], launcher: Option<&str>, own: &Own) -> Vec<Need> {
    let current = semver::Version::parse(&own.launcher).unwrap_or_else(|_| semver::Version::new(0, 0, 0));
    let same_launcher = launcher.is_none_or(|l| l == own.launcher);
    addons
        .iter()
        .map(|h| {
            let mine = own.have.get(&h.id);
            if h.builtin {
                let differs = mine.is_none_or(|m| m.version != h.version);
                if differs && same_launcher {
                    return Need::Blocked(Blocker::Builtin {
                        name: h.name.clone(),
                        version: h.version.clone(),
                    });
                }
                return Need::Have;
            }
            if crate::updates::managed::is_managed(&h.id) {
                return match mine {
                    Some(m) if m.version == h.version => Need::Have,
                    _ => Need::Blocked(Blocker::Managed {
                        name: h.name.clone(),
                        version: h.version.clone(),
                        mine: mine.map(|m| m.version.clone()),
                    }),
                };
            }
            let other_copy = |m: &Have| match (&m.from, &h.registry) {
                (Some(from), Some(host)) => !from.eq_ignore_ascii_case(host),
                _ => false,
            };
            match (mine, listing(&own.catalog, h, &current)) {
                (Some(m), _) if m.version == h.version && !other_copy(m) => Need::Have,
                (Some(m), Err(_)) if m.version == h.version => Need::Have,
                (mine, Ok((addon, v))) => Need::Install(Box::new(Install {
                    addon: addon.clone(),
                    version: v.clone(),
                    replaces: mine.map(|m| m.version.clone()),
                })),
                (_, Err(why)) => Need::Blocked(Blocker::Addon {
                    name: h.name.clone(),
                    version: h.version.clone(),
                    why,
                }),
            }
        })
        .collect()
}

/// Whether a newer listing than `own`'s could have the host's copy of one of `addons`: this one doesn't, and this
/// player's copy isn't that download. [`needs`] doesn't tell, as another copy at the host's version is one it has
/// when the host's isn't listed.
pub fn may_be_listed_since(addons: &[HostAddon], own: &Own) -> bool {
    let current = semver::Version::parse(&own.launcher).unwrap_or_else(|_| semver::Version::new(0, 0, 0));
    addons
        .iter()
        .filter(|h| !h.builtin && !crate::updates::managed::is_managed(&h.id))
        .filter_map(|h| Some((h, h.registry.as_deref()?)))
        .any(|(h, sha)| {
            let same = own.have.get(&h.id).is_some_and(|m| {
                m.version == h.version
                    && m.from
                        .as_deref()
                        .is_some_and(|from| from.eq_ignore_ascii_case(sha))
            });
            !same
                && matches!(
                    listing(&own.catalog, h, &current),
                    Err(Unlisted::NotListed | Unlisted::OtherCopy)
                )
        })
}

/// What matching the host's `addons` takes, with `launcher`, `game` and `dlc` from the host when known.
pub fn plan(
    addons: &[HostAddon],
    launcher: Option<&str>,
    game: HostGame<'_>,
    dlc: Option<bool>,
    own: &Own,
) -> Plan {
    let mut out = Plan::default();
    if let Some(host) = launcher.filter(|l| *l != own.launcher) {
        let version = |v: &str| semver::Version::parse(v).ok();
        out.blockers.push(Blocker::Launcher {
            host: host.to_owned(),
            host_older: version(host)
                .zip(version(&own.launcher))
                .is_some_and(|(host, mine)| host < mine),
        });
    }
    if own.plays_another_game(game) {
        out.blockers.push(Blocker::Game);
    }
    if let (Some(host), Some(mine)) = (dlc, own.dlc)
        && host != mine
    {
        out.blockers.push(Blocker::Dlc);
    }
    for need in needs(addons, launcher, own) {
        match need {
            Need::Have => {}
            Need::Install(install) => out.installs.push(*install),
            Need::Blocked(blocker) => out.blockers.push(blocker),
        }
    }
    out
}

/// The plan for a host's full fingerprint, as the session reports it once it arrived.
pub fn plan_for(host: &HostPrint, own: &Own) -> Plan {
    plan(
        &host.addons,
        Some(host.launcher.as_str()).filter(|l| !l.is_empty()),
        HostGame {
            exe_sha256: Some(host.exe_sha256.as_str()).filter(|g| !g.is_empty()),
            version: host.game_version.as_deref(),
        },
        host.dlc,
        own,
    )
}

/// How far [`install_all`] has got: `done` of `total` addons, `bytes` of `total_bytes`, and the addon it is
/// at, with the version of the player's copy it replaces.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Progress {
    pub done: usize,
    pub total: usize,
    pub bytes: u64,
    pub total_bytes: u64,
    pub name: String,
    pub version: String,
    pub replacing: Option<String>,
    /// How far reading the addon files is, once the installs are in.
    pub reading: Option<Reading>,
}

/// Installs one listed version, reporting the bytes downloaded so far.
pub type Installer<'a> = dyn Fn(&Addon, &catalog::Version, &dyn Fn(u64)) -> Result<(), String> + 'a;

/// Installs `plan`'s addons one by one with `install`, each only while `latest` (the Addon Browser's listing
/// now) still lists the host's copy. The error names the addon and what went wrong.
pub fn install_all(
    plan: &Plan,
    latest: &[Addon],
    launcher: &semver::Version,
    install: &Installer<'_>,
    progress: &dyn Fn(&Progress),
) -> Result<(), String> {
    let mut now = Progress {
        total: plan.installs.len(),
        total_bytes: plan.bytes(),
        ..Progress::default()
    };
    for one in &plan.installs {
        now.name = one.addon.name.clone();
        now.version = one.version.version.to_string();
        now.replacing = one.replaces.as_ref().map(ToString::to_string);
        progress(&now);
        let wanted = HostAddon {
            id: one.addon.id.clone(),
            name: one.addon.name.clone(),
            version: one.version.version.clone(),
            registry: Some(one.version.sha256.clone()),
            content: None,
            order: None,
            builtin: false,
        };
        let listed = listing(latest, &wanted, launcher).map_err(|why| match why {
            Unlisted::OtherCopy => format!(
                "Discover's {} {} is no longer the host's copy",
                one.addon.name, one.version.version
            ),
            Unlisted::NotListed | Unlisted::NeedsLauncher => format!(
                "Discover no longer lists {} {}",
                one.addon.name, one.version.version
            ),
        })?;
        let (addon, version) = listed;
        let before = now.bytes;
        let report = |n: u64| {
            let mut at = now.clone();
            at.bytes = before + n.min(version.size);
            progress(&at);
        };
        install(addon, version, &report)
            .map_err(|e| format!("{} {}: {e}", one.addon.name, one.version.version))?;
        now.bytes = before + version.size;
        now.done += 1;
        progress(&now);
    }
    Ok(())
}

/// Installs a listed version from the Addon Browser the way its page does, with what it requires, into no
/// profile in particular: a new addon goes into every profile, off. The download is checked against the
/// listing's SHA-256. `kept` is told the name of each addon whose copy it replaced, and where that copy is now.
pub fn install_listed(
    store: &Store,
    catalog: &[Addon],
    addon: &Addon,
    v: &catalog::Version,
    kept: &dyn Fn(&str, PathBuf),
    bytes: &dyn Fn(u64),
) -> Result<(), String> {
    catalog::requires::install_for_room(store, catalog, addon, v, kept, &|e| {
        if let Event::Stage(Stage::Downloading(n)) = e {
            bytes(n);
        }
    })
    .map(|_| ())
    .map_err(|e| e.to_string())
}

/// The room profile for the host's addons: each of `addons` that `installed` has at the host's version on,
/// in the host's load order, with the host's option values; `cosmetic` (this player's own cosmetic addons)
/// on after them; anything else off. An addon whose requirements aren't on stays off.
pub fn room_profile(
    addons: &[HostAddon],
    options: &BTreeMap<String, BTreeMap<String, Value>>,
    cosmetic: &[String],
    installed: &BTreeMap<String, AddonManifest>,
    kept: Option<&Profile>,
) -> Profile {
    built_profile(ROOM_PROFILE, addons, options, cosmetic, installed, kept)
}

/// The career profile for a career's set, as [`room_profile`] builds one for a host's addons: the set's
/// addons at their versions, order and options, then this player's own `cosmetic` addons except the ones the
/// set `left_out`, whatever this launcher makes of them. Built-in entries are the launcher's own.
pub fn career_profile(
    set: &CareerProfile,
    left_out: &[String],
    cosmetic: &[String],
    installed: &BTreeMap<String, AddonManifest>,
    kept: Option<&Profile>,
) -> Profile {
    let addons: Vec<HostAddon> = set.addons.iter().filter(|a| !a.builtin).cloned().collect();
    let cosmetic: Vec<String> = cosmetic
        .iter()
        .filter(|id| !left_out.contains(id))
        .cloned()
        .collect();
    built_profile(CAREER_PROFILE, &addons, &set.options, &cosmetic, installed, kept)
}

fn built_profile(
    name: &str,
    addons: &[HostAddon],
    options: &BTreeMap<String, BTreeMap<String, Value>>,
    cosmetic: &[String],
    installed: &BTreeMap<String, AddonManifest>,
    kept: Option<&Profile>,
) -> Profile {
    let mut ranked: Vec<&HostAddon> = addons
        .iter()
        .filter(|h| h.id != CORE_ID)
        .filter(|h| installed.get(&h.id).is_some_and(|m| m.version == h.version))
        .collect();
    ranked.sort_by(|a, b| match (a.order, b.order) {
        (Some(x), Some(y)) => x.cmp(&y),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => a.id.cmp(&b.id),
    });
    let mut on: Vec<String> = ranked.iter().map(|h| h.id.clone()).collect();
    for id in cosmetic {
        let shown = installed
            .get(id)
            .is_some_and(|m| m.multiplayer() == Multiplayer::Cosmetic);
        if shown && !on.contains(id) && id != CORE_ID {
            on.push(id.clone());
        }
    }
    loop {
        let lacking = lacking(&on, installed);
        if lacking.is_empty() {
            break;
        }
        on.retain(|id| !lacking.contains(id));
    }
    let mut p = Profile::new(name);
    if let Some(kept) = kept {
        p.applied = kept.applied.clone();
        p.state = kept.state.clone();
        p.shader = kept.shader.clone();
    }
    for id in &on {
        p.set_enabled(id, true).ok();
    }
    for m in installed
        .values()
        .filter(|m| m.id != CORE_ID && !m.is_builtin() && m.id != crate::updates::managed::ID)
    {
        p.add_addon(&m.id).ok();
    }
    p.options = options
        .iter()
        .filter(|(id, _)| on.contains(id))
        .map(|(id, values)| (id.clone(), values.clone()))
        .collect();
    p
}

/// The addons of `on` that require one `on` doesn't have.
fn lacking(on: &[String], installed: &BTreeMap<String, AddonManifest>) -> Vec<String> {
    let set: BTreeSet<&str> = on.iter().map(String::as_str).chain([CORE_ID]).collect();
    on.iter()
        .filter(|id| {
            installed
                .get(id.as_str())
                .is_some_and(|m| m.requires.iter().any(|r| !set.contains(r.id.as_str())))
        })
        .cloned()
        .collect()
}

/// Gives `p` the player's `own` option values that a match leaves out. A cosmetic addon plays with the player's
/// own values, unless the room compares it. Any other addon takes them only for
/// its cosmetic options that have no value yet: a value the host or a career's setup gives stays. One that binds
/// the database changes what the build makes of the addon, which the match compares, so it keeps its default;
/// the core's own are counted the same whatever their value.
fn keep_own_options(p: &mut Profile, own: &Profile, installed: &BTreeMap<String, AddonManifest>) {
    let on: Vec<String> = p.enabled().map(str::to_owned).collect();
    for m in on.iter().filter_map(|id| installed.get(id)) {
        let own = own.options.get(&m.id);
        if m.multiplayer() == Multiplayer::Cosmetic && !p.compared.contains(&m.id) {
            p.options.remove(&m.id);
            if let Some(own) = own {
                p.options.insert(m.id.clone(), own.clone());
            }
            continue;
        }
        for o in m
            .options
            .iter()
            .filter(|o| o.multiplayer == Some(Multiplayer::Cosmetic))
            .filter(|o| m.id == CORE_ID || o.binds != Binds::Db)
        {
            if let Some(value) = own.and_then(|own| own.get(&o.id)) {
                p.options
                    .entry(m.id.clone())
                    .or_default()
                    .entry(o.id.clone())
                    .or_insert_with(|| value.clone());
            }
        }
    }
}

/// Whether `m`, installed from the Addon Browser download `from`, is the version `catalog` lists with that
/// download: the copy anyone in a room can install to match it.
pub fn is_listed(catalog: &[Addon], m: &AddonManifest, from: Option<&str>) -> bool {
    let Some(sha) = from else {
        return false;
    };
    catalog.iter().find(|a| a.id == m.id).is_some_and(|a| {
        a.listed()
            .into_iter()
            .any(|v| v.version == m.version && v.sha256.trim().eq_ignore_ascii_case(sha.trim()))
    })
}

/// The Addon Browser's listing as it is now, else as the launcher last saved it.
pub fn listing_now(root: &Path) -> Option<Vec<Addon>> {
    catalog::fetch(root).ok().or_else(|| catalog::cached(root))
}

/// The listing to check the installed addons against: the saved one while it is [`catalog::recent`] and as new as
/// they are, else [`listing_now`].
pub fn listing_for_installed(store: &Store) -> Option<Vec<Addon>> {
    recent_for_installed(store).or_else(|| listing_now(&store.root))
}

/// The recent saved listing, unless an addon was installed since from a download it doesn't list. One installed before
/// it was saved was taken off the Addon Browser, and a newer listing says the same.
fn recent_for_installed(store: &Store) -> Option<Vec<Addon>> {
    let (listed, saved) = catalog::recent(&store.root)?;
    let since = |m: &AddonManifest| {
        std::fs::metadata(store.registry_install_path(&m.id))
            .and_then(|f| f.modified())
            .is_ok_and(|at| at >= saved)
    };
    store
        .addons()
        .ok()?
        .values()
        .filter(|m| since(m))
        .all(|m| {
            let from = catalog::installed_from(store, m);
            from.is_none() || is_listed(&listed, m, from.as_deref())
        })
        .then_some(listed)
}

/// Why a room's game leaves off a cosmetic addon of the player's own. The Addon Browser's copy, as installed,
/// is not part of the match between players. Any other goes only into a private race room whose host has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Barred {
    /// The installed copy isn't a download the Addon Browser lists.
    NotListed,
    /// The addon's folder was changed after the install.
    Changed,
    /// The install left no file list to check the folder with.
    NoList,
    /// The Addon Browser's listing can't be read.
    Unreachable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftOff {
    pub id: String,
    pub name: String,
    pub why: Barred,
}

/// What a room can't use of the addons a profile has on.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RoomCheck {
    /// The addons the Addon Browser doesn't list as installed here. A public room can't use them, as the
    /// players who join couldn't install them.
    pub unlisted: Vec<String>,
    /// The cosmetic addons only a private race room can use, which compares them ([`host_compares`]).
    pub barred: Vec<LeftOff>,
    /// Whether the Addon Browser's listing was read.
    pub listing: bool,
}

/// Addons a player installs: not built in, and not the one the launcher keeps up to date itself.
fn players_own(store: &Store, m: &AddonManifest) -> bool {
    !store.is_builtin(&m.id) && m.id != crate::updates::managed::ID
}

fn barred(store: &Store, listed: Option<&[Addon]>, m: &AddonManifest) -> Option<LeftOff> {
    let why = match listed {
        None => Barred::Unreachable,
        Some(listed) if !is_listed(listed, m, catalog::installed_from(store, m).as_deref()) => {
            Barred::NotListed
        }
        Some(_) => match since_install(&store.addon_dir(&m.id)) {
            SinceInstall::Unchanged => return None,
            SinceInstall::Changed => Barred::Changed,
            SinceInstall::NoList => Barred::NoList,
        },
    };
    Some(LeftOff {
        id: m.id.clone(),
        name: m.name.clone(),
        why,
    })
}

/// The cosmetic addons among `on` that a room can't use. `listing` is read only when there is one to check.
fn barred_among<'a>(
    store: &Store,
    on: impl Iterator<Item = &'a str>,
    installed: &BTreeMap<String, AddonManifest>,
    listing: impl FnOnce() -> Option<Vec<Addon>>,
) -> Vec<LeftOff> {
    let cosmetic: Vec<&AddonManifest> = on
        .filter_map(|id| installed.get(id))
        .filter(|m| players_own(store, m) && m.multiplayer() == Multiplayer::Cosmetic)
        .collect();
    if cosmetic.is_empty() {
        return Vec::new();
    }
    let listed = listing();
    cosmetic
        .into_iter()
        .filter_map(|m| barred(store, listed.as_deref(), m))
        .collect()
}

/// The cosmetic addons `profile` has on that its player, hosting a private race room, lists for everyone to have:
/// the ones that aren't the Addon Browser's own copies, or can't be checked. It reads their files, so keep it off
/// the UI thread.
pub fn host_compares(
    store: &Store,
    profile: &Profile,
    listing: impl FnOnce() -> Option<Vec<Addon>>,
) -> crate::Result<Vec<String>> {
    let left_off = barred_among(store, profile.enabled(), &store.addons()?, listing);
    Ok(left_off.into_iter().map(|l| l.id).collect())
}

/// [`host_compares`] for one room, read again only once the profile has other addons or versions on. What was
/// read without the Addon Browser's listing isn't kept.
#[derive(Default)]
pub struct HostCompares(Mutex<Option<(Vec<String>, Vec<String>)>>);

impl HostCompares {
    pub fn ids(
        &self,
        store: &Store,
        profile: &Profile,
        listing: impl FnOnce() -> Option<Vec<Addon>>,
    ) -> crate::Result<Vec<String>> {
        let installed = store.addons()?;
        let on: Vec<String> = profile
            .enabled()
            .filter_map(|id| installed.get(id))
            .map(|m| format!("{} {}", m.id, m.version))
            .collect();
        let mut known = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, ids)) = known.as_ref().filter(|(at, _)| *at == on) {
            return Ok(ids.clone());
        }
        let mut unchecked = false;
        let ids = host_compares(store, profile, || {
            let listed = listing();
            unchecked = listed.is_none();
            listed
        })?;
        *known = (!unchecked).then(|| (on, ids.clone()));
        Ok(ids)
    }
}

/// The cosmetic addons `profile` has on that a room can't use. It reads their files, so keep it off the UI
/// thread.
pub fn barred_on(
    store: &Store,
    profile: &str,
    listing: impl FnOnce() -> Option<Vec<Addon>>,
) -> crate::Result<Vec<LeftOff>> {
    let installed = store.addons()?;
    let profile = store.profile(profile)?;
    Ok(barred_among(store, profile.enabled(), &installed, listing))
}

/// Turns off in the profile `name`, one a room built, the cosmetic addons a room can't use, with what
/// requires them: for a game started again after the profile was written.
pub fn turn_off_barred(
    store: &Store,
    name: &str,
    listing: impl FnOnce() -> Option<Vec<Addon>>,
) -> crate::Result<Vec<LeftOff>> {
    let installed = store.addons()?;
    let mut profile = store.profile(name)?;
    let left_off = barred_among(store, profile.enabled(), &installed, listing);
    if left_off.is_empty() {
        return Ok(left_off);
    }
    let mut off: Vec<String> = left_off.iter().map(|l| l.id.clone()).collect();
    while !off.is_empty() {
        for id in &off {
            profile.set_enabled(id, false).ok();
        }
        let on: Vec<String> = profile.enabled().map(str::to_owned).collect();
        off = lacking(&on, &installed);
        off.retain(|id| id != CORE_ID);
    }
    store.save_profile(&profile)?;
    Ok(left_off)
}

/// What a room being created can't use of the addons `profile` has on.
pub fn room_check(
    store: &Store,
    profile: &str,
    listing: impl FnOnce() -> Option<Vec<Addon>>,
) -> crate::Result<RoomCheck> {
    let installed = store.addons()?;
    let profile = store.profile(profile)?;
    let own: Vec<&AddonManifest> = profile
        .enabled()
        .filter_map(|id| installed.get(id))
        .filter(|m| players_own(store, m))
        .collect();
    if own.is_empty() {
        return Ok(RoomCheck {
            listing: true,
            ..RoomCheck::default()
        });
    }
    let listed = listing();
    let catalog = listed.as_deref().unwrap_or_default();
    Ok(RoomCheck {
        unlisted: own
            .iter()
            .filter(|m| !is_listed(catalog, m, catalog::installed_from(store, m).as_deref()))
            .map(|m| m.name.clone())
            .collect(),
        barred: own
            .iter()
            .filter(|m| m.multiplayer() == Multiplayer::Cosmetic)
            .filter_map(|m| barred(store, listed.as_deref(), m))
            .collect(),
        listing: listed.is_some(),
    })
}

/// Writes the room profile for the host's addons ([`room_profile`]) with this player's cosmetic addons and
/// cosmetic option values from `own_profile` when that profile reads, and returns it as the store reads it
/// back, with the cosmetic addons it left off ([`Barred`]). A stopped `watch` leaves the saved one as it is, also when
/// it stops while the listing is fetched: the player may be on the way to another room by then.
pub fn write_room_profile(
    store: &Store,
    addons: &[HostAddon],
    options: &BTreeMap<String, BTreeMap<String, Value>>,
    own_profile: &str,
    listing: impl FnOnce() -> Option<Vec<Addon>>,
    watch: &ReadWatch,
) -> crate::Result<(Profile, Vec<LeftOff>)> {
    let installed = store.addons()?;
    let own = store.profile(own_profile).ok();
    let mut cosmetic: Vec<String> = own.iter().flat_map(|p| p.enabled().map(str::to_owned)).collect();
    let mut left_off = barred_among(store, cosmetic.iter().map(String::as_str), &installed, listing);
    cosmetic.retain(|id| left_off.iter().all(|l| l.id != *id));
    let kept = store.profile(ROOM_PROFILE).ok();
    let mut p = room_profile(addons, options, &cosmetic, &installed, kept.as_ref());
    p.compared = p
        .enabled()
        .filter(|id| addons.iter().any(|h| h.id == *id))
        .filter(|id| {
            installed
                .get(*id)
                .is_some_and(|m| m.multiplayer() == Multiplayer::Cosmetic)
        })
        .map(str::to_owned)
        .collect();
    if let Some(own) = &own {
        keep_own_options(&mut p, own, &installed);
    }
    left_off.retain(|l| p.enabled().all(|id| id != l.id));
    watch.check()?;
    store.save_profile(&p)?;
    Ok((store.profile(ROOM_PROFILE)?, left_off))
}

/// Writes the career profile for a career's set ([`career_profile`]) with this player's cosmetic addons and
/// cosmetic option values from `own_profile`, and returns it as [`write_room_profile`] does. `calendar` is the race
/// weekends the career's calendar was given, whose tracks the build keeps first.
pub fn write_career_profile(
    store: &Store,
    set: &CareerProfile,
    left_out: &[String],
    calendar: CareerCalendar,
    own_profile: &str,
    listing: impl FnOnce() -> Option<Vec<Addon>>,
) -> crate::Result<(Profile, Vec<LeftOff>)> {
    let installed = store.addons()?;
    let own = store.profile(own_profile).ok();
    let mut cosmetic: Vec<String> = own.iter().flat_map(|p| p.enabled().map(str::to_owned)).collect();
    cosmetic.retain(|id| !left_out.contains(id));
    let mut left_off = barred_among(store, cosmetic.iter().map(String::as_str), &installed, listing);
    cosmetic.retain(|id| left_off.iter().all(|l| l.id != *id));
    let kept = store.profile(CAREER_PROFILE).ok();
    let mut p = career_profile(set, left_out, &cosmetic, &installed, kept.as_ref());
    p.calendar = calendar;
    if let Some(own) = &own {
        keep_own_options(&mut p, own, &installed);
    }
    left_off.retain(|l| p.enabled().all(|id| id != l.id));
    store.save_profile(&p)?;
    Ok((store.profile(CAREER_PROFILE)?, left_off))
}

/// `set` as a career of `kind` plays it: with the options the career's `setup` gives the kind's own addon over
/// the set's, the same on both players' games.
pub fn with_setup(mut set: CareerProfile, kind: CareerKind, setup: Option<&Value>) -> CareerProfile {
    let values = kind.setup_options(setup);
    if let Some(id) = kind.addons().first().filter(|_| !values.is_empty()) {
        set.options.entry((*id).to_owned()).or_default().extend(values);
    }
    set
}

/// The candidate for the addon `id` that a career's kind can't be played without, whether or not this player
/// has it on: the installed copy when `listed` holds its download, else the newest version `launcher` can
/// install. `None` when neither is there.
pub fn needed_candidate(
    id: &str,
    own: &Own,
    listed: &[Addon],
    launcher: &semver::Version,
) -> Option<SetCandidate> {
    let addon = listed.iter().find(|a| a.id == id)?;
    let have = own.have.get(id);
    let installed = have.and_then(|h| {
        addon
            .listed()
            .into_iter()
            .find(|v| v.version == h.version && h.from.as_deref() == Some(v.sha256.as_str()))
    });
    let v = installed.or_else(|| addon.offered(launcher))?;
    Some(SetCandidate {
        id: addon.id.clone(),
        name: addon.name.clone(),
        version: v.version.to_string(),
        registry: registry_sha(&v.sha256),
        builtin: false,
        cosmetic: false,
        order: None,
        options: None,
    })
}

/// A career's set as the room server takes it, made from `ids` alone ([`CareerKind::set_addons`] and the extras
/// picked for the career) and never from a profile: each as `offer` has it (as [`needed_candidate`] makes them),
/// in the order of `ids`, which is the set's load order. A Real Liveries companion `offer` doesn't have is left
/// out ([`is_companion`]); any other id it doesn't have is in the error, so the career isn't made without it.
pub fn career_candidates(
    ids: &[String],
    offer: impl Fn(&str) -> Option<SetCandidate>,
) -> std::result::Result<Vec<SetCandidate>, Vec<String>> {
    let mut out: Vec<SetCandidate> = Vec::new();
    let mut missing = Vec::new();
    for id in ids {
        if out.iter().any(|c| c.id == *id) || missing.contains(id) {
            continue;
        }
        match offer(id) {
            Some(c) => out.push(SetCandidate {
                builtin: false,
                cosmetic: false,
                order: Some(out.len()),
                options: None,
                ..c
            }),
            None if is_companion(id) => {}
            None => missing.push(id.clone()),
        }
    }
    if missing.is_empty() { Ok(out) } else { Err(missing) }
}

/// The most the room server takes of one addon's option values, as JSON with every character in ASCII.
const SET_OPTIONS_MAX: usize = 8 << 10;

/// The option values an addon goes into a career's set with.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CareerOptions {
    /// Every value the match counts, the ones at their default too: the room server compares the whole list with
    /// each player's fingerprint. `None` when all are at their default, which needs no list.
    pub values: Option<BTreeMap<String, Value>>,
    /// The options that aren't at their default because of the player's values, with those.
    pub changed: Vec<(AddonOption, Value)>,
    /// Why a value stays at its default, for the log.
    pub refused: Vec<String>,
}

/// What a career of `kind` with `setup` takes of `given`, one player's option values for its addon `m`. An option
/// that is cosmetic, a key, hidden or on a career setup page doesn't count: the career or each player decides it.
/// A value `m` doesn't take stays at its default.
pub fn career_options(
    m: &AddonManifest,
    given: &BTreeMap<String, Value>,
    kind: CareerKind,
    setup: Option<&Value>,
) -> CareerOptions {
    let mut out = CareerOptions::default();
    if given.is_empty() || m.multiplayer() == Multiplayer::Cosmetic {
        return out;
    }
    let pages = [&m.career_setup, &m.career_setup_my_team];
    let set_up = |id: &String| pages.into_iter().flatten().any(|page| page.options.contains(id));
    let mut p = Profile::new(CAREER_PROFILE);
    let mut values = BTreeMap::new();
    for (id, value) in given {
        let Some(o) = m.options.iter().find(|o| o.id == *id) else {
            out.refused.push(format!("{} has no option {id}", m.id));
            continue;
        };
        if o.hidden || o.kind.is_button() || o.multiplayer == Some(Multiplayer::Cosmetic) || set_up(id) {
            continue;
        }
        match o.normalise(value) {
            None => out
                .refused
                .push(format!("{}.{id} doesn't take the value it has", m.id)),
            Some(v) if v == o.default_value() => {}
            Some(v) => {
                out.changed.push((o.clone(), v.clone()));
                values.insert(id.clone(), v);
            }
        }
    }
    if values.is_empty() {
        return out;
    }
    if kind.addons().first() == Some(&m.id.as_str()) {
        values.extend(kind.setup_options(setup));
    }
    p.options.insert(m.id.clone(), values);
    let counted = counted_options(m, &p);
    if ascii_len(&counted) > SET_OPTIONS_MAX {
        out.changed.clear();
        out.refused
            .push(format!("{}'s values are more than a career's set holds", m.id));
        return out;
    }
    out.values = Some(counted);
    out
}

fn ascii_len(values: &BTreeMap<String, Value>) -> usize {
    let text = serde_json::to_string(values).unwrap_or_default();
    text.chars()
        .map(|c| if c.is_ascii() { 1 } else { 6 * c.len_utf16() })
        .sum()
}

/// `catalog` with the addons only career rooms list (`room`) that it doesn't have.
pub fn with_room_addons(mut catalog: Vec<Addon>, room: Vec<Addon>) -> Vec<Addon> {
    for addon in room {
        if !catalog.iter().any(|a| a.id == addon.id) {
            catalog.push(addon);
        }
    }
    catalog
}

fn registry_sha(sha: &str) -> Option<String> {
    (sha.len() == 64 && sha.bytes().all(|b| b.is_ascii_hexdigit())).then(|| sha.to_ascii_lowercase())
}

/// What a career's set needs here: [`needs`] for each addon that isn't built in. The launcher's own addons
/// follow the launcher, not the set.
pub fn career_plan(set: &CareerProfile, own: &Own) -> Plan {
    let addons: Vec<HostAddon> = set.addons.iter().filter(|a| !a.builtin).cloned().collect();
    let mut out = Plan::default();
    for need in needs(&addons, None, own) {
        match need {
            Need::Have => {}
            Need::Install(install) => out.installs.push(*install),
            Need::Blocked(blocker) => out.blockers.push(blocker),
        }
    }
    out
}

#[cfg(test)]
mod tests;
