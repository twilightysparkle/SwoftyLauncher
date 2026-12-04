//! Folders on the Addons page: Built In, one for each category, one for each
//! modpack and the player's own. A folder's addons sit together in the load
//! order, so moving a folder moves every addon in it. A modpack's folder holds
//! exactly the modpack's addons in the modpack's order; an addon two modpacks
//! share shows in both and loads where the first of them is.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use swofty_addon::manifest::Category;

use crate::addons::builtin::CORE_ID;
use crate::profile::{Profile, ProfileAddon};

pub const FILE: &str = "folders.json";

const NONE: &str = "none";

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Key {
    BuiltIn,
    Category(Category),
    Own(String),
    Pack(String),
}

impl Key {
    pub fn parse(s: &str) -> Option<Self> {
        if s == "built-in" {
            return Some(Self::BuiltIn);
        }
        if let Some(id) = s.strip_prefix("folder:") {
            return Some(Self::Own(id.to_owned()));
        }
        if let Some(id) = s.strip_prefix("pack:") {
            return Some(Self::Pack(id.to_owned()));
        }
        let name = s.strip_prefix("category:")?;
        serde_json::from_value(serde_json::Value::String(name.to_owned()))
            .ok()
            .map(Self::Category)
    }

    pub fn text(&self) -> String {
        match self {
            Self::BuiltIn => "built-in".to_owned(),
            Self::Category(c) => match serde_json::to_value(c) {
                Ok(serde_json::Value::String(name)) => format!("category:{name}"),
                _ => format!("category:{c:?}"),
            },
            Self::Own(id) => format!("folder:{id}"),
            Self::Pack(id) => format!("pack:{id}"),
        }
    }

    pub fn is_pack(&self) -> bool {
        matches!(self, Self::Pack(_))
    }

    /// Built In and modpack folders hold a fixed set of addons: nothing is dragged in or out.
    pub fn is_fixed(&self) -> bool {
        matches!(self, Self::BuiltIn | Self::Pack(_))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Folder {
    pub id: String,
    pub name: String,
    #[serde(flatten, default, skip_serializing_if = "BTreeMap::is_empty")]
    pub unknown: BTreeMap<String, serde_json::Value>,
}

/// A modpack the player installed: its addons in load order.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Pack {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default)]
    pub addons: Vec<String>,
    #[serde(flatten, default, skip_serializing_if = "BTreeMap::is_empty")]
    pub unknown: BTreeMap<String, serde_json::Value>,
}

/// The player's folders, where they put addons and which folders are closed.
/// An addon they never moved is in its category's folder, or in none. An
/// addon of a modpack is in the folder of the first modpack that has it.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Folders {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<Folder>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub packs: Vec<Pack>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub placed: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub collapsed: BTreeSet<String>,
    #[serde(flatten, default, skip_serializing_if = "BTreeMap::is_empty")]
    pub unknown: BTreeMap<String, serde_json::Value>,
}

/// The folder an addon is in when the player hasn't moved it.
pub fn default_place(builtin: bool, category: Option<Category>) -> Option<Key> {
    match builtin {
        true => Some(Key::BuiltIn),
        false => category.map(Key::Category),
    }
}

impl Folders {
    pub fn place(&self, id: &str, builtin: bool, category: Option<Category>) -> Option<Key> {
        let default = default_place(builtin, category);
        if builtin || id == CORE_ID {
            return Some(Key::BuiltIn);
        }
        if let Some(pack) = self.pack_of(id) {
            return Some(Key::Pack(pack.id.clone()));
        }
        match self.placed.get(id).map(String::as_str) {
            Some(NONE) => None,
            Some(s) => match Key::parse(s) {
                Some(Key::Own(f)) if self.folder(&f).is_some() => Some(Key::Own(f)),
                Some(k @ Key::Category(_)) => Some(k),
                _ => default,
            },
            None => default,
        }
    }

    /// Puts `id` in `place`, remembering it only when it isn't the addon's default.
    pub fn set_place(&mut self, id: &str, place: Option<&Key>, default: Option<&Key>) {
        if place == default {
            self.placed.remove(id);
        } else {
            let text = place.map_or_else(|| NONE.to_owned(), Key::text);
            self.placed.insert(id.to_owned(), text);
        }
    }

    pub fn folder(&self, id: &str) -> Option<&Folder> {
        self.folders.iter().find(|f| f.id == id)
    }

    pub fn pack(&self, id: &str) -> Option<&Pack> {
        self.packs.iter().find(|p| p.id == id)
    }

    /// The first modpack with the addon `id`, whose folder it loads in.
    pub fn pack_of(&self, id: &str) -> Option<&Pack> {
        self.packs.iter().find(|p| p.addons.iter().any(|a| a == id))
    }

    /// Adds the modpack `pack`, or brings an installed one up to date where it is.
    pub fn put_pack(&mut self, pack: Pack) {
        match self.packs.iter_mut().find(|p| p.id == pack.id) {
            Some(p) => {
                p.name = pack.name;
                p.icon = pack.icon;
                p.addons = pack.addons;
            }
            None => self.packs.push(pack),
        }
    }

    /// Removes the modpack `id`'s folder; its addons go back to their own folders.
    pub fn remove_pack(&mut self, id: &str) {
        self.packs.retain(|p| p.id != id);
        self.collapsed.remove(&Key::Pack(id.to_owned()).text());
    }

    /// Puts the modpacks in the order their folders have in `entries`; true when that changed it.
    pub fn follow_packs(&mut self, entries: &[Entry]) -> bool {
        let order: Vec<&str> = entries
            .iter()
            .filter_map(|e| match e.folder() {
                Some(Key::Pack(id)) => Some(id.as_str()),
                _ => None,
            })
            .collect();
        let before: Vec<String> = self.packs.iter().map(|p| p.id.clone()).collect();
        self.packs
            .sort_by_key(|p| order.iter().position(|o| *o == p.id).unwrap_or(usize::MAX));
        self.packs.iter().map(|p| &p.id).ne(before.iter())
    }

    pub fn name(&self, key: &Key) -> String {
        match key {
            Key::BuiltIn => "Built In".to_owned(),
            Key::Category(c) => c.label().to_owned(),
            Key::Own(id) => self.folder(id).map_or_else(|| id.clone(), |f| f.name.clone()),
            Key::Pack(id) => self.pack(id).map_or_else(|| id.clone(), |p| p.name.clone()),
        }
    }

    /// Makes a folder named `name` and returns its key.
    pub fn create(&mut self, name: &str) -> Key {
        let next = self
            .folders
            .iter()
            .filter_map(|f| f.id.strip_prefix('f')?.parse::<u32>().ok())
            .max()
            .map_or(1, |n| n + 1);
        let id = format!("f{next}");
        self.folders.push(Folder {
            id: id.clone(),
            name: name.to_owned(),
            unknown: BTreeMap::new(),
        });
        Key::Own(id)
    }

    pub fn rename(&mut self, id: &str, name: &str) -> bool {
        match self.folders.iter_mut().find(|f| f.id == id) {
            Some(f) => {
                f.name = name.to_owned();
                true
            }
            None => false,
        }
    }

    /// Removes the folder `id`; its addons go back to their own folders.
    pub fn remove(&mut self, id: &str) {
        let key = Key::Own(id.to_owned()).text();
        self.folders.retain(|f| f.id != id);
        self.placed.retain(|_, k| *k != key);
        self.collapsed.remove(&key);
    }

    pub fn is_collapsed(&self, key: &Key) -> bool {
        self.collapsed.contains(&key.text())
    }

    pub fn set_collapsed(&mut self, key: &Key, collapsed: bool) {
        match collapsed {
            true => self.collapsed.insert(key.text()),
            false => self.collapsed.remove(&key.text()),
        };
    }

    /// Checks a name for a folder of the player's own, other than `except`.
    pub fn check_name(&self, name: &str, except: Option<&str>) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Give the folder a name".to_owned());
        }
        if name.chars().count() > 40 {
            return Err("Folder names are at most 40 characters".to_owned());
        }
        let taken = self
            .folders
            .iter()
            .filter(|f| Some(f.id.as_str()) != except)
            .map(|f| f.name.as_str())
            .chain(["Built In"])
            .chain(Category::ALL.iter().map(|c| c.label()))
            .any(|n| n.eq_ignore_ascii_case(name));
        match taken {
            true => Err(format!("There is already a folder named {name}")),
            false => Ok(()),
        }
    }
}

/// A top-level item of the list: an addon in no folder, or a folder and its addons.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    Addon(String),
    Folder(Key, Vec<String>),
}

impl Entry {
    pub fn folder(&self) -> Option<&Key> {
        match self {
            Self::Folder(k, _) => Some(k),
            Self::Addon(_) => None,
        }
    }
}

/// Where a moved addon or folder goes, by index into the list before the move.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Spot {
    Top(usize),
    In(Key, usize),
}

/// Groups `order` into folders: each folder sits where its first addon was,
/// and Built In comes first.
pub fn group(order: impl IntoIterator<Item = String>, place: impl Fn(&str) -> Option<Key>) -> Vec<Entry> {
    let mut entries: Vec<Entry> = Vec::new();
    let mut at: HashMap<Key, usize> = HashMap::new();
    for id in order {
        let key = match id == CORE_ID {
            true => Some(Key::BuiltIn),
            false => place(&id),
        };
        match key {
            None => entries.push(Entry::Addon(id)),
            Some(k) => match at.get(&k) {
                Some(&i) => {
                    if let Entry::Folder(_, members) = &mut entries[i] {
                        members.push(id);
                    }
                }
                None => {
                    at.insert(k.clone(), entries.len());
                    entries.push(Entry::Folder(k, vec![id]));
                }
            },
        }
    }
    if let Some(i) = at.get(&Key::BuiltIn).copied().filter(|&i| i > 0) {
        let built_in = entries.remove(i);
        entries.insert(0, built_in);
    }
    entries
}

/// [`group`] with the modpacks `packs`: each modpack's folder holds every one
/// of its addons in `order`, in the modpack's order, and the modpack folders
/// keep the order of `packs`. An addon in several modpacks shows in each, and
/// [`flatten`] loads it in the first.
pub fn group_packs(
    order: impl IntoIterator<Item = String>,
    place: impl Fn(&str) -> Option<Key>,
    packs: &[Pack],
) -> Vec<Entry> {
    let order: Vec<String> = order.into_iter().collect();
    let mut entries = group(order.iter().cloned(), &place);
    if packs.is_empty() {
        return entries;
    }
    let present: HashSet<&str> = order
        .iter()
        .map(String::as_str)
        .filter(|id| place(id).is_some_and(|k| k.is_pack()))
        .collect();
    let slots: Vec<usize> = (0..entries.len())
        .filter(|&i| entries[i].folder().is_some_and(Key::is_pack))
        .collect();
    let mut held: Vec<Entry> = slots.iter().map(|&i| entries[i].clone()).collect();
    let rank = |e: &Entry| match e.folder() {
        Some(Key::Pack(id)) => packs.iter().position(|p| p.id == *id).unwrap_or(usize::MAX),
        _ => usize::MAX,
    };
    held.sort_by_key(rank);
    for (&i, e) in slots.iter().zip(held) {
        entries[i] = e;
    }
    let mut last: Option<usize> = None;
    for pack in packs {
        let key = Key::Pack(pack.id.clone());
        let mut seen = HashSet::new();
        let members: Vec<String> = pack
            .addons
            .iter()
            .filter(|a| present.contains(a.as_str()) && seen.insert(a.as_str()))
            .cloned()
            .collect();
        match entries.iter().position(|e| e.folder() == Some(&key)) {
            Some(i) => {
                entries[i] = Entry::Folder(key, members);
                last = Some(i);
            }
            None if members.is_empty() => {}
            None => {
                let at = last.map_or(entries.len(), |i| i + 1);
                entries.insert(at, Entry::Folder(key, members));
                last = Some(at);
            }
        }
    }
    entries
}

/// The load order of `entries`: an addon listed twice loads the first time.
pub fn flatten(entries: &[Entry]) -> Vec<String> {
    let mut seen = HashSet::new();
    entries
        .iter()
        .flat_map(|e| match e {
            Entry::Addon(id) => std::slice::from_ref(id),
            Entry::Folder(_, members) => members.as_slice(),
        })
        .filter(|id| seen.insert(id.as_str()))
        .cloned()
        .collect()
}

/// The first top-level index anything can move to: below Built In.
pub fn floor(entries: &[Entry]) -> usize {
    usize::from(matches!(entries.first(), Some(Entry::Folder(Key::BuiltIn, _))))
}

/// Where `id` is: its folder (or none) and its index there.
pub fn locate(entries: &[Entry], id: &str) -> Option<(Option<Key>, usize)> {
    entries.iter().enumerate().find_map(|(i, e)| match e {
        Entry::Addon(a) if a == id => Some((None, i)),
        Entry::Folder(k, members) => members.iter().position(|m| m == id).map(|j| (Some(k.clone()), j)),
        _ => None,
    })
}

/// Moves the addon `id` to `spot` and returns the folder it is now in. Addons
/// in Built In don't move, and nothing moves into Built In or above it.
pub fn move_addon(entries: &mut Vec<Entry>, id: &str, spot: &Spot) -> Option<Option<Key>> {
    move_addons(entries, &[id.to_owned()], spot)
        .pop()
        .map(|(_, place)| place)
}

/// Moves the addons `ids` to `spot` together, in their load order, and
/// returns each one that moved with the folder it is now in. Addons in Built
/// In or a modpack don't move, nothing moves into Built In, a modpack or above
/// Built In, and a spot between two of the moving addons moves nothing.
pub fn move_addons(entries: &mut Vec<Entry>, ids: &[String], spot: &Spot) -> Vec<(String, Option<Key>)> {
    if matches!(spot, Spot::In(Key::Pack(_), _)) {
        return Vec::new();
    }
    let picked: HashSet<&str> = ids.iter().map(String::as_str).collect();
    let moving: Vec<String> = entries
        .iter()
        .flat_map(|e| match e {
            Entry::Addon(id) => std::slice::from_ref(id),
            Entry::Folder(k, _) if k.is_fixed() => &[],
            Entry::Folder(_, members) => members.as_slice(),
        })
        .filter(|id| picked.contains(id.as_str()))
        .cloned()
        .collect();
    if moving.is_empty() {
        return Vec::new();
    }
    let moves = |id: &String| moving.contains(id);
    let loose = |e: &Entry| matches!(e, Entry::Addon(id) if moves(id));
    let spot = match spot {
        Spot::In(Key::BuiltIn, _) => Spot::Top(floor(entries)),
        Spot::Top(i) => Spot::Top((*i).max(floor(entries))),
        s => s.clone(),
    };
    let to = match &spot {
        Spot::Top(i) => {
            let row = |k: usize| entries.get(k).is_some_and(loose);
            if *i > 0 && row(i - 1) && row(*i) {
                return Vec::new();
            }
            i - entries[..(*i).min(entries.len())]
                .iter()
                .filter(|e| loose(e))
                .count()
        }
        Spot::In(key, j) => {
            let members = entries.iter().find_map(|e| match e {
                Entry::Folder(k, m) if k == key => Some(m.as_slice()),
                _ => None,
            });
            let members = members.unwrap_or_default();
            let row = |k: usize| members.get(k).is_some_and(moves);
            if *j > 0 && row(j - 1) && row(*j) {
                return Vec::new();
            }
            j - members[..(*j).min(members.len())]
                .iter()
                .filter(|id| moves(id))
                .count()
        }
    };
    entries.retain(|e| !loose(e));
    for e in entries.iter_mut() {
        if let Entry::Folder(k, members) = e
            && !k.is_fixed()
        {
            members.retain(|id| !moves(id));
        }
    }
    let place = match spot {
        Spot::Top(_) => {
            let at = to.min(entries.len());
            entries.splice(at..at, moving.iter().cloned().map(Entry::Addon));
            None
        }
        Spot::In(key, _) => {
            if !entries.iter().any(|e| e.folder() == Some(&key)) {
                entries.push(Entry::Folder(key.clone(), Vec::new()));
            }
            if let Some(Entry::Folder(_, members)) = entries.iter_mut().find(|e| e.folder() == Some(&key)) {
                let at = to.min(members.len());
                members.splice(at..at, moving.iter().cloned());
            }
            Some(key)
        }
    };
    moving.into_iter().map(|id| (id, place.clone())).collect()
}

/// Moves the folder `key` to the top-level index `to`, taken before the move.
pub fn move_folder(entries: &mut Vec<Entry>, key: &Key, to: usize) -> bool {
    if *key == Key::BuiltIn {
        return false;
    }
    let Some(from) = entries.iter().position(|e| e.folder() == Some(key)) else {
        return false;
    };
    let mut to = to.max(floor(entries));
    let folder = entries.remove(from);
    if from < to {
        to -= 1;
    }
    entries.insert(to.min(entries.len()), folder);
    from != to
}

/// Where the arrows in an addon's panel move it: one place up or down among
/// what shares its folder, or the list's top level for one in none.
pub fn step(entries: &[Entry], id: &str, up: bool) -> Option<Spot> {
    let (folder, j) = locate(entries, id)?;
    match folder {
        Some(Key::BuiltIn | Key::Pack(_)) => None,
        Some(k) => {
            let len = entries
                .iter()
                .find_map(|e| match e {
                    Entry::Folder(f, m) if *f == k => Some(m.len()),
                    _ => None,
                })
                .unwrap_or(0);
            match up {
                true => (j > 0).then(|| Spot::In(k, j - 1)),
                false => (j + 1 < len).then(|| Spot::In(k, j + 2)),
            }
        }
        None => match up {
            true => (j > floor(entries)).then(|| Spot::Top(j - 1)),
            false => (j + 1 < entries.len()).then(|| Spot::Top(j + 2)),
        },
    }
}

/// Puts the profile's addons in `order`. Installed addons in `add` that the
/// profile doesn't list yet join it, off; addons `order` leaves out keep
/// their order after it.
pub fn reorder(p: &mut Profile, order: &[String], add: &dyn Fn(&str) -> bool) {
    let mut rest: Vec<Option<ProfileAddon>> = std::mem::take(&mut p.addons).into_iter().map(Some).collect();
    let at: HashMap<String, usize> = rest
        .iter()
        .enumerate()
        .filter_map(|(i, a)| a.as_ref().map(|a| (a.id.clone(), i)))
        .collect();
    for id in order {
        match at.get(id) {
            Some(&i) => p.addons.extend(rest[i].take()),
            None if add(id) => p.addons.push(ProfileAddon {
                id: id.clone(),
                enabled: false,
                unknown: BTreeMap::new(),
            }),
            None => {}
        }
    }
    p.addons.extend(rest.into_iter().flatten());
}

/// Puts the profile's addons in folder order; true when that moved any.
pub fn arrange(p: &mut Profile, place: impl Fn(&str) -> Option<Key>) -> bool {
    arrange_packs(p, place, &[])
}

/// [`arrange`] with the modpacks `packs`, whose addons load in the modpack's order.
pub fn arrange_packs(p: &mut Profile, place: impl Fn(&str) -> Option<Key>, packs: &[Pack]) -> bool {
    if p.is_vanilla() {
        return false;
    }
    let order = flatten(&group_packs(p.addons.iter().map(|a| a.id.clone()), place, packs));
    if p.addons.iter().map(|a| &a.id).eq(order.iter()) {
        return false;
    }
    reorder(p, &order, &|_| false);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    fn place(id: &str) -> Option<Key> {
        match id.split_once('.').map(|(k, _)| k) {
            Some("s") => Some(Key::Category(Category::Seasons)),
            Some("ai") => Some(Key::Category(Category::Ai)),
            Some("mine") => Some(Key::Own("f1".into())),
            Some("tsm") => Some(Key::BuiltIn),
            _ => None,
        }
    }

    fn seasons() -> Key {
        Key::Category(Category::Seasons)
    }

    #[test]
    fn keys_read_back() {
        for k in [
            Key::BuiltIn,
            Key::Category(Category::Ai),
            Key::Category(Category::Seasons),
            Key::Own("f3".into()),
        ] {
            assert_eq!(Key::parse(&k.text()), Some(k));
        }
        assert_eq!(Key::Category(Category::Ai).text(), "category:ai");
        assert_eq!(Key::parse("category:hovercraft"), None);
    }

    #[test]
    fn folders_sit_where_their_first_addon_was_and_built_in_leads() {
        let order = ids(&[
            "swofty.core",
            "x.a",
            "s.one",
            "ai.one",
            "x.b",
            "s.two",
            "tsm.mods",
        ]);
        let entries = group(order, place);
        assert_eq!(
            entries,
            vec![
                Entry::Folder(Key::BuiltIn, ids(&["swofty.core", "tsm.mods"])),
                Entry::Addon("x.a".into()),
                Entry::Folder(seasons(), ids(&["s.one", "s.two"])),
                Entry::Folder(Key::Category(Category::Ai), ids(&["ai.one"])),
                Entry::Addon("x.b".into()),
            ]
        );
        assert_eq!(
            flatten(&entries),
            ids(&[
                "swofty.core",
                "tsm.mods",
                "x.a",
                "s.one",
                "s.two",
                "ai.one",
                "x.b"
            ])
        );
    }

    #[test]
    fn an_addon_dropped_in_a_folder_keeps_the_others_order() {
        let mut entries = group(ids(&["swofty.core", "s.one", "s.two", "x.a"]), place);
        assert_eq!(
            move_addon(&mut entries, "x.a", &Spot::In(seasons(), 1)),
            Some(Some(seasons()))
        );
        assert_eq!(flatten(&entries), ids(&["swofty.core", "s.one", "x.a", "s.two"]));
        assert_eq!(
            move_addon(&mut entries, "s.one", &Spot::In(seasons(), 3)),
            Some(Some(seasons()))
        );
        assert_eq!(flatten(&entries), ids(&["swofty.core", "x.a", "s.two", "s.one"]));
        assert_eq!(move_addon(&mut entries, "s.two", &Spot::Top(0)), Some(None));
        assert_eq!(
            entries,
            vec![
                Entry::Folder(Key::BuiltIn, ids(&["swofty.core"])),
                Entry::Addon("s.two".into()),
                Entry::Folder(seasons(), ids(&["x.a", "s.one"])),
            ],
            "nothing goes above Built In"
        );
    }

    fn moved(list: &[&str], place: Option<Key>) -> Vec<(String, Option<Key>)> {
        list.iter().map(|id| ((*id).to_owned(), place.clone())).collect()
    }

    #[test]
    fn ticked_addons_move_together_in_load_order() {
        let mut entries = group(ids(&["swofty.core", "x.a", "x.b", "x.c", "x.d", "x.e"]), place);
        assert_eq!(
            move_addons(&mut entries, &ids(&["x.d", "x.b"]), &Spot::Top(6)),
            moved(&["x.b", "x.d"], None),
            "the order they were ticked in doesn't matter"
        );
        assert_eq!(
            flatten(&entries),
            ids(&["swofty.core", "x.a", "x.c", "x.e", "x.b", "x.d"])
        );
    }

    #[test]
    fn ticked_addons_drop_above_or_below_a_row() {
        let order = ids(&["swofty.core", "x.a", "x.b", "x.c", "x.d", "x.e"]);
        let mut above = group(order.clone(), place);
        move_addons(&mut above, &ids(&["x.c", "x.e"]), &Spot::Top(1));
        assert_eq!(
            flatten(&above),
            ids(&["swofty.core", "x.c", "x.e", "x.a", "x.b", "x.d"])
        );
        let mut below = group(order.clone(), place);
        move_addons(&mut below, &ids(&["x.a", "x.c"]), &Spot::Top(5));
        assert_eq!(
            flatten(&below),
            ids(&["swofty.core", "x.b", "x.d", "x.a", "x.c", "x.e"])
        );
        let mut top = group(order, place);
        move_addons(&mut top, &ids(&["x.b", "x.d"]), &Spot::Top(0));
        assert_eq!(
            flatten(&top),
            ids(&["swofty.core", "x.b", "x.d", "x.a", "x.c", "x.e"]),
            "nothing goes above Built In"
        );
    }

    #[test]
    fn ticked_addons_drop_into_a_folder() {
        let mut entries = group(
            ids(&["swofty.core", "x.a", "s.one", "s.two", "x.b", "x.c"]),
            place,
        );
        assert_eq!(
            move_addons(&mut entries, &ids(&["x.a", "x.c"]), &Spot::In(seasons(), 1)),
            moved(&["x.a", "x.c"], Some(seasons()))
        );
        assert_eq!(
            entries,
            vec![
                Entry::Folder(Key::BuiltIn, ids(&["swofty.core"])),
                Entry::Folder(seasons(), ids(&["s.one", "x.a", "x.c", "s.two"])),
                Entry::Addon("x.b".into()),
            ]
        );
        assert_eq!(
            move_addons(&mut entries, &ids(&["s.one", "x.c"]), &Spot::In(seasons(), 4)),
            moved(&["s.one", "x.c"], Some(seasons())),
            "to the end of the folder they are in"
        );
        assert_eq!(
            flatten(&entries),
            ids(&["swofty.core", "x.a", "s.two", "s.one", "x.c", "x.b"])
        );
    }

    #[test]
    fn ticked_addons_from_several_folders_land_together() {
        let ai = Key::Category(Category::Ai);
        let order = ids(&["swofty.core", "x.a", "s.one", "s.two", "ai.one", "ai.two", "x.b"]);
        let mut out = group(order.clone(), place);
        assert_eq!(
            move_addons(&mut out, &ids(&["ai.two", "s.one", "x.a"]), &Spot::Top(4)),
            moved(&["x.a", "s.one", "ai.two"], None)
        );
        assert_eq!(
            out,
            vec![
                Entry::Folder(Key::BuiltIn, ids(&["swofty.core"])),
                Entry::Folder(seasons(), ids(&["s.two"])),
                Entry::Folder(ai.clone(), ids(&["ai.one"])),
                Entry::Addon("x.a".into()),
                Entry::Addon("s.one".into()),
                Entry::Addon("ai.two".into()),
                Entry::Addon("x.b".into()),
            ]
        );
        let mut into = group(order, place);
        assert_eq!(
            move_addons(&mut into, &ids(&["s.two", "x.b"]), &Spot::In(ai.clone(), 0)),
            moved(&["s.two", "x.b"], Some(ai.clone()))
        );
        assert_eq!(
            flatten(&into),
            ids(&["swofty.core", "x.a", "s.one", "s.two", "x.b", "ai.one", "ai.two"])
        );
    }

    #[test]
    fn a_drop_between_two_ticked_addons_moves_nothing() {
        let order = ids(&["swofty.core", "x.a", "x.b", "x.c", "s.one", "s.two", "s.three"]);
        let before = group(order, place);
        let mut entries = before.clone();
        assert!(move_addons(&mut entries, &ids(&["x.a", "x.b", "s.three"]), &Spot::Top(2)).is_empty());
        assert!(
            move_addons(
                &mut entries,
                &ids(&["s.one", "s.two", "x.c"]),
                &Spot::In(seasons(), 1)
            )
            .is_empty()
        );
        assert_eq!(entries, before);
        assert!(!move_addons(&mut entries, &ids(&["x.a", "x.c"]), &Spot::Top(2)).is_empty());
        assert_eq!(
            flatten(&entries),
            ids(&["swofty.core", "x.a", "x.c", "x.b", "s.one", "s.two", "s.three"]),
            "a drop next to one ticked addon gathers the others there"
        );
    }

    #[test]
    fn ticked_built_in_addons_stay_put() {
        let mut entries = group(ids(&["swofty.core", "tsm.mods", "x.a", "x.b"]), place);
        assert!(move_addons(&mut entries, &ids(&["swofty.core", "tsm.mods"]), &Spot::Top(3)).is_empty());
        assert_eq!(
            move_addons(
                &mut entries,
                &ids(&["tsm.mods", "x.b"]),
                &Spot::In(Key::BuiltIn, 0)
            ),
            moved(&["x.b"], None)
        );
        assert_eq!(flatten(&entries), ids(&["swofty.core", "tsm.mods", "x.b", "x.a"]));
    }

    fn move_one_before_multi(entries: &mut Vec<Entry>, id: &str, spot: &Spot) -> Option<Option<Key>> {
        let (from, j) = locate(entries, id)?;
        if from == Some(Key::BuiltIn) {
            return None;
        }
        let remove_member = |entries: &mut Vec<Entry>, key: &Key, j: usize| {
            if let Some(Entry::Folder(_, members)) = entries.iter_mut().find(|e| e.folder() == Some(key)) {
                members.remove(j);
            }
        };
        let spot = match spot {
            Spot::In(Key::BuiltIn, _) => Spot::Top(floor(entries)),
            Spot::Top(i) => Spot::Top((*i).max(floor(entries))),
            s => s.clone(),
        };
        match &spot {
            Spot::Top(i) => {
                let mut i = *i;
                match &from {
                    None => {
                        entries.remove(j);
                        if j < i {
                            i -= 1;
                        }
                    }
                    Some(k) => remove_member(entries, k, j),
                }
                entries.insert(i.min(entries.len()), Entry::Addon(id.to_owned()));
                Some(None)
            }
            Spot::In(key, i) => {
                let mut i = *i;
                match &from {
                    None => {
                        entries.remove(j);
                    }
                    Some(k) => {
                        remove_member(entries, k, j);
                        if k == key && j < i {
                            i -= 1;
                        }
                    }
                }
                if !entries.iter().any(|e| e.folder() == Some(key)) {
                    entries.push(Entry::Folder(key.clone(), Vec::new()));
                }
                if let Some(Entry::Folder(_, members)) = entries.iter_mut().find(|e| e.folder() == Some(key))
                {
                    members.insert(i.min(members.len()), id.to_owned());
                }
                Some(Some(key.clone()))
            }
        }
    }

    #[test]
    fn one_ticked_addon_moves_as_a_single_drag_did() {
        let order = ids(&[
            "swofty.core",
            "tsm.mods",
            "x.a",
            "s.one",
            "s.two",
            "s.three",
            "x.b",
            "ai.one",
            "ai.two",
            "x.c",
        ]);
        let start = group(order.clone(), place);
        let mut spots: Vec<Spot> = (0..=start.len() + 1).map(Spot::Top).collect();
        for key in [
            seasons(),
            Key::Category(Category::Ai),
            Key::Own("f1".into()),
            Key::BuiltIn,
        ] {
            spots.extend((0..=4).map(|j| Spot::In(key.clone(), j)));
        }
        for id in &order {
            for spot in &spots {
                let (mut old, mut new, mut many) = (start.clone(), start.clone(), start.clone());
                let was = move_one_before_multi(&mut old, id, spot);
                assert_eq!(move_addon(&mut new, id, spot), was, "{id} to {spot:?}");
                assert_eq!(new, old, "{id} to {spot:?}");
                let placed = move_addons(&mut many, std::slice::from_ref(id), spot);
                assert_eq!(placed.first().map(|(_, k)| k.clone()), was, "{id} to {spot:?}");
                assert_eq!(many, old, "{id} to {spot:?}");
            }
        }
    }

    #[test]
    fn moving_a_folder_moves_its_addons() {
        let mut entries = group(ids(&["swofty.core", "s.one", "s.two", "x.a", "ai.one"]), place);
        assert!(move_folder(&mut entries, &seasons(), 4));
        assert_eq!(
            flatten(&entries),
            ids(&["swofty.core", "x.a", "ai.one", "s.one", "s.two"])
        );
        assert!(move_folder(&mut entries, &seasons(), 0));
        assert_eq!(
            flatten(&entries),
            ids(&["swofty.core", "s.one", "s.two", "x.a", "ai.one"])
        );
        assert!(!move_folder(&mut entries, &Key::BuiltIn, 3));
    }

    #[test]
    fn built_in_addons_stay_put() {
        let mut entries = group(ids(&["swofty.core", "tsm.mods", "x.a"]), place);
        assert_eq!(move_addon(&mut entries, "tsm.mods", &Spot::Top(2)), None);
        assert_eq!(
            move_addon(&mut entries, "x.a", &Spot::In(Key::BuiltIn, 0)),
            Some(None)
        );
        assert_eq!(flatten(&entries), ids(&["swofty.core", "tsm.mods", "x.a"]));
    }

    #[test]
    fn arrows_step_within_a_folder_or_the_top_level() {
        let entries = group(ids(&["swofty.core", "x.a", "s.one", "s.two", "x.b"]), place);
        assert_eq!(step(&entries, "x.a", true), None);
        assert_eq!(step(&entries, "x.a", false), Some(Spot::Top(3)));
        assert_eq!(step(&entries, "s.one", true), None);
        assert_eq!(step(&entries, "s.one", false), Some(Spot::In(seasons(), 2)));
        assert_eq!(step(&entries, "s.two", false), None);
        assert_eq!(step(&entries, "x.b", false), None);
        let mut moved = entries.clone();
        move_addon(&mut moved, "s.one", &Spot::In(seasons(), 2));
        assert_eq!(
            flatten(&moved),
            ids(&["swofty.core", "x.a", "s.two", "s.one", "x.b"])
        );
        let mut moved = entries.clone();
        move_addon(&mut moved, "x.a", &Spot::Top(3));
        assert_eq!(
            flatten(&moved),
            ids(&["swofty.core", "s.one", "s.two", "x.a", "x.b"])
        );
    }

    #[test]
    fn arrange_gathers_a_profile_by_folder_and_keeps_switches() {
        let mut p = Profile::new("t");
        for (id, on) in [("x.a", true), ("s.one", false), ("x.b", true), ("s.two", true)] {
            p.set_enabled(id, on).unwrap();
        }
        assert!(arrange(&mut p, place));
        let order: Vec<(&str, bool)> = p.addons.iter().map(|a| (a.id.as_str(), a.enabled)).collect();
        assert_eq!(
            order,
            [
                ("swofty.core", true),
                ("x.a", true),
                ("s.one", false),
                ("s.two", true),
                ("x.b", true)
            ]
        );
        assert!(!arrange(&mut p, place));
    }

    #[test]
    fn reorder_adds_unlisted_addons_off_and_keeps_strays() {
        let mut p = Profile::new("t");
        p.set_enabled("x.a", true).unwrap();
        p.set_enabled("gone.c", true).unwrap();
        reorder(&mut p, &ids(&["swofty.core", "x.new", "x.a"]), &|id| {
            id == "x.new"
        });
        let order: Vec<(&str, bool)> = p.addons.iter().map(|a| (a.id.as_str(), a.enabled)).collect();
        assert_eq!(
            order,
            [
                ("swofty.core", true),
                ("x.new", false),
                ("x.a", true),
                ("gone.c", true)
            ]
        );
    }

    #[test]
    fn places_fall_back_to_the_category_and_forget_removed_folders() {
        let mut f = Folders::default();
        assert_eq!(
            f.place("a", false, Some(Category::Ai)),
            Some(Key::Category(Category::Ai))
        );
        assert_eq!(f.place("a", false, None), None);
        let mine = f.create("Liveries");
        assert_eq!(mine, Key::Own("f1".into()));
        f.set_place("a", Some(&mine), Some(&Key::Category(Category::Ai)));
        f.set_place("b", None, Some(&Key::Category(Category::Cars)));
        f.set_place(
            "c",
            Some(&Key::Category(Category::Cars)),
            Some(&Key::Category(Category::Cars)),
        );
        assert_eq!(f.place("a", false, Some(Category::Ai)), Some(mine.clone()));
        assert_eq!(f.place("b", false, Some(Category::Cars)), None);
        assert!(!f.placed.contains_key("c"), "a default place isn't stored");
        assert_eq!(f.place("x", true, Some(Category::Ai)), Some(Key::BuiltIn));
        f.set_collapsed(&mine, true);
        assert_eq!(f.create("Other"), Key::Own("f2".into()));
        f.remove("f1");
        assert_eq!(
            f.place("a", false, Some(Category::Ai)),
            Some(Key::Category(Category::Ai))
        );
        assert!(f.collapsed.is_empty());
        let json = serde_json::to_string(&f).unwrap();
        assert_eq!(serde_json::from_str::<Folders>(&json).unwrap(), f);
    }

    #[test]
    fn folder_names_are_unique_and_short() {
        let mut f = Folders::default();
        f.create("Liveries");
        assert!(f.check_name("liveries", None).is_err());
        assert!(f.check_name("liveries", Some("f1")).is_ok());
        assert!(f.check_name("Seasons", None).is_err());
        assert!(f.check_name("built in", None).is_err());
        assert!(f.check_name("  ", None).is_err());
        assert!(f.check_name(&"x".repeat(41), None).is_err());
        assert!(f.check_name("2026 grid", None).is_ok());
    }

    fn pack(id: &str, addons: &[&str]) -> Pack {
        Pack {
            id: id.into(),
            name: id.to_uppercase(),
            icon: None,
            addons: ids(addons),
            unknown: BTreeMap::new(),
        }
    }

    fn with_packs(packs: Vec<Pack>) -> Folders {
        Folders {
            packs,
            ..Folders::default()
        }
    }

    fn packed(f: &Folders) -> impl Fn(&str) -> Option<Key> + '_ {
        move |id| match id {
            "swofty.core" => Some(Key::BuiltIn),
            _ => f.place(
                id,
                false,
                place(id).and_then(|k| match k {
                    Key::Category(c) => Some(c),
                    _ => None,
                }),
            ),
        }
    }

    #[test]
    fn a_modpack_folder_holds_its_addons_in_its_own_order() {
        let f = with_packs(vec![pack("seasons", &["s.one", "s.one-real", "s.two", "x.prog"])]);
        let order = ids(&[
            "swofty.core",
            "x.a",
            "s.two",
            "x.prog",
            "s.one-real",
            "s.one",
            "ai.one",
        ]);
        let entries = group_packs(order, packed(&f), &f.packs);
        assert_eq!(
            entries,
            vec![
                Entry::Folder(Key::BuiltIn, ids(&["swofty.core"])),
                Entry::Addon("x.a".into()),
                Entry::Folder(
                    Key::Pack("seasons".into()),
                    ids(&["s.one", "s.one-real", "s.two", "x.prog"])
                ),
                Entry::Folder(Key::Category(Category::Ai), ids(&["ai.one"])),
            ],
            "the addons a player already had moved in"
        );
    }

    #[test]
    fn a_shared_addon_shows_in_both_modpacks_and_loads_in_the_first() {
        let mut f = with_packs(vec![
            pack("a", &["x.one", "x.shared"]),
            pack("b", &["x.shared", "x.two"]),
        ]);
        let order = ids(&["swofty.core", "x.two", "x.loose", "x.one", "x.shared"]);
        let entries = group_packs(order.clone(), packed(&f), &f.packs);
        assert_eq!(
            entries,
            vec![
                Entry::Folder(Key::BuiltIn, ids(&["swofty.core"])),
                Entry::Folder(Key::Pack("a".into()), ids(&["x.one", "x.shared"])),
                Entry::Addon("x.loose".into()),
                Entry::Folder(Key::Pack("b".into()), ids(&["x.shared", "x.two"])),
            ]
        );
        assert_eq!(
            flatten(&entries),
            ids(&["swofty.core", "x.one", "x.shared", "x.loose", "x.two"])
        );
        let mut moved = entries.clone();
        assert!(move_folder(&mut moved, &Key::Pack("b".into()), 1));
        assert!(f.follow_packs(&moved));
        assert_eq!(f.packs[0].id, "b");
        let again = group_packs(flatten(&moved), packed(&f), &f.packs);
        assert_eq!(
            flatten(&again),
            ids(&["swofty.core", "x.shared", "x.two", "x.one", "x.loose"]),
            "moving b above a loads the shared addon in b"
        );
        assert_eq!(group_packs(flatten(&again), packed(&f), &f.packs), again);
    }

    #[test]
    fn a_modpack_whose_addons_all_load_elsewhere_still_shows() {
        let f = with_packs(vec![pack("a", &["x.one", "x.two"]), pack("b", &["x.two"])]);
        let entries = group_packs(
            ids(&["swofty.core", "x.one", "x.two", "x.c"]),
            packed(&f),
            &f.packs,
        );
        assert_eq!(
            entries,
            vec![
                Entry::Folder(Key::BuiltIn, ids(&["swofty.core"])),
                Entry::Folder(Key::Pack("a".into()), ids(&["x.one", "x.two"])),
                Entry::Folder(Key::Pack("b".into()), ids(&["x.two"])),
                Entry::Addon("x.c".into()),
            ]
        );
        assert_eq!(flatten(&entries), ids(&["swofty.core", "x.one", "x.two", "x.c"]));
    }

    #[test]
    fn nothing_moves_in_or_out_of_a_modpack() {
        let f = with_packs(vec![pack("a", &["x.one", "x.two"])]);
        let mut entries = group_packs(
            ids(&["swofty.core", "x.one", "x.two", "x.c"]),
            packed(&f),
            &f.packs,
        );
        let before = entries.clone();
        assert!(move_addons(&mut entries, &ids(&["x.one"]), &Spot::Top(3)).is_empty());
        assert!(move_addons(&mut entries, &ids(&["x.c"]), &Spot::In(Key::Pack("a".into()), 0)).is_empty());
        assert_eq!(step(&entries, "x.two", true), None);
        assert_eq!(entries, before);
        assert_eq!(
            move_addons(&mut entries, &ids(&["x.c", "x.one"]), &Spot::Top(1)),
            moved(&["x.c"], None),
            "a ticked modpack addon stays while the others move"
        );
    }

    #[test]
    fn arranging_a_profile_follows_the_modpack_and_keeps_switches() {
        let f = with_packs(vec![pack("p", &["s.one", "s.one-real", "x.prog"])]);
        let mut p = Profile::new("t");
        for (id, on) in [
            ("x.prog", true),
            ("x.a", true),
            ("s.one-real", false),
            ("s.one", true),
        ] {
            p.set_enabled(id, on).unwrap();
        }
        assert!(arrange_packs(&mut p, packed(&f), &f.packs));
        let order: Vec<(&str, bool)> = p.addons.iter().map(|a| (a.id.as_str(), a.enabled)).collect();
        assert_eq!(
            order,
            [
                ("swofty.core", true),
                ("s.one", true),
                ("s.one-real", false),
                ("x.prog", true),
                ("x.a", true)
            ]
        );
        assert!(!arrange_packs(&mut p, packed(&f), &f.packs));
    }

    #[test]
    fn modpacks_are_kept_put_and_removed() {
        let mut f = Folders::default();
        f.put_pack(pack("a", &["x.one"]));
        f.put_pack(pack("b", &["x.two"]));
        f.put_pack(pack("a", &["x.one", "x.three"]));
        assert_eq!(
            f.packs.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
            ["a", "b"]
        );
        assert_eq!(f.place("x.three", false, None), Some(Key::Pack("a".into())));
        f.placed.insert("x.two".into(), "none".into());
        assert_eq!(f.place("x.two", false, None), Some(Key::Pack("b".into())));
        assert_eq!(f.name(&Key::Pack("a".into())), "A");
        assert_eq!(Key::parse("pack:a"), Some(Key::Pack("a".into())));
        f.set_collapsed(&Key::Pack("b".into()), true);
        f.remove_pack("b");
        assert_eq!(f.place("x.two", false, None), None);
        assert!(f.collapsed.is_empty());
        let json = serde_json::to_string(&f).unwrap();
        assert_eq!(serde_json::from_str::<Folders>(&json).unwrap(), f);
        let old: Folders = serde_json::from_str(r#"{"collapsed":["category:ai"]}"#).unwrap();
        assert!(old.packs.is_empty());
    }
}
