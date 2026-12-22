//! The addons a build leaves every database change and career type out of, because the game can't read one of their
//! changes. A career keeps the database it started with, so one started with only some of its addon's changes would
//! stay incomplete after the addon is updated. What the addons have outside the database stays: careers saved with
//! them need it, and a database without their rows never asks for it.

use std::collections::BTreeMap;

use super::addons::OnAddon;
use super::database::addon_of;
use super::records::{Record, Resolved};
use crate::games::f1_manager_24::volta::{Failed, Named};

#[derive(Debug, Default)]
pub struct Held {
    /// By addon id, the line for the player.
    lines: BTreeMap<String, String>,
}

impl Held {
    pub fn has(&self, addon: &str) -> bool {
        self.lines.contains_key(addon)
    }

    /// Takes in the addons of the changes `unreadable`, and the addons `on` that require one of them. False when that
    /// adds none.
    pub fn add(&mut self, on: &[OnAddon], resolved: &Resolved, unreadable: &[Failed]) -> bool {
        let before = self.lines.len();
        let without = |addon: &OnAddon| match resolved.of("career").iter().any(|r| r.addon == addon.id) {
            true => {
                "Its database changes are left out and no new career of it can be started until that is fixed. Your \
                 saved careers still work."
            }
            false => {
                "Its database changes are left out, so a career you start now won't have them. Your saved careers \
                 still work."
            }
        };
        for addon in on.iter().filter(|a| !self.has(&a.id)).collect::<Vec<_>>() {
            let mut parts: Vec<&str> = unreadable
                .iter()
                .filter(|f| addon_of(&f.id) == addon.id)
                .filter_map(|f| f.id.split_once('/'))
                .map(|(_, part)| part)
                .collect();
            parts.sort_unstable();
            parts.dedup();
            if parts.is_empty() {
                continue;
            }
            let line = format!(
                "{name} {} has a mistake in its database part {} that F1 Manager 2024 can't read. {} Update {name}.",
                addon.version,
                parts.join(", "),
                without(addon),
                name = addon.name,
            );
            self.lines.insert(addon.id.clone(), line);
        }
        loop {
            let next = on.iter().filter(|a| !self.has(&a.id)).find_map(|a| {
                let needed = on
                    .iter()
                    .find(|n| self.has(&n.id) && a.requires.contains(&n.id))?;
                Some((a, needed))
            });
            let Some((addon, needed)) = next else {
                break;
            };
            let line = format!(
                "{} needs {needed}, which has a mistake that F1 Manager 2024 can't read. {} Update {needed}.",
                addon.name,
                without(addon),
                needed = needed.name,
            );
            self.lines.insert(addon.id.clone(), line);
        }
        self.lines.len() > before
    }

    /// `changes` without the ones of these addons.
    pub fn changes(&self, changes: &[Named]) -> Vec<Named> {
        changes
            .iter()
            .filter(|c| !self.has(addon_of(&c.id)))
            .cloned()
            .collect()
    }

    /// The database records and career types of `resolved` without the ones of these addons, and nothing else.
    pub fn records(&self, resolved: &Resolved) -> Resolved {
        let kept = |registry: &str| -> (String, Vec<Record>) {
            let list = resolved.of(registry).iter().filter(|r| !self.has(&r.addon));
            (registry.to_owned(), list.cloned().collect())
        };
        Resolved {
            records: BTreeMap::from([kept("db"), kept("career")]),
            ..Resolved::default()
        }
    }

    /// One line for the player for each of the addons, in the order they are `on`.
    pub fn lines(&self, on: &[OnAddon]) -> Vec<String> {
        on.iter().filter_map(|a| self.lines.get(&a.id).cloned()).collect()
    }
}
