mod render;
mod requests;
mod session;

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use crate::manifest::{AddonManifest, AddonNeed, AddonOption};
use crate::profile::Profile;

pub use render::{render_ops, render_text, when_holds};
pub use requests::{Merge, Requests, merge};
pub use session::{
    SessionAddon, SessionMap, SessionMfd, SessionMod, SessionOption, SessionOptionPages, SessionPageRow,
    SessionPlainSaves, SessionRoute, SessionSaves, SessionScreen, SessionSettings, SessionState, SessionUi,
    routes, screen_file, screens,
};
pub use swofty_addon::option::{
    MAX_CHOICES, MAX_ID_LEN, MAX_SLIDER_STEPS, State, keybind_states, valid_option_id,
};

pub const SCHEMA: u32 = 1;
pub const SETTINGS_FILE: &str = "swofty/settings.json";
pub const RESTART_COMMAND: &str = "swofty_restart";
pub const UI_DIR: &str = "swofty/ui";

/// Group visible options for display only. Loose options come before any heading.
/// Named sections and their members keep the order of their first appearance.
pub fn option_sections<T>(
    options: &[T],
    section: impl Fn(&T) -> Option<&str>,
) -> Vec<(Option<&str>, Vec<&T>)> {
    let mut sections = Vec::new();
    let mut indices = BTreeMap::new();
    let mut loose = Vec::new();
    for option in options {
        if let Some(name) = section(option).map(str::trim) {
            let i = *indices.entry(name).or_insert_with(|| {
                sections.push((Some(name), Vec::new()));
                sections.len() - 1
            });
            sections[i].1.push(option);
        } else {
            loose.push(option);
        }
    }
    if !loose.is_empty() {
        sections.insert(0, (None, loose));
    }
    sections
}

/// The addons on in a build, each with its version: what an op's `when.addon` and an option's `needs`
/// are checked against.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OnAddons {
    on: BTreeMap<String, semver::Version>,
    off: BTreeSet<(String, String)>,
}

impl OnAddons {
    pub fn new<'a>(on: impl IntoIterator<Item = &'a AddonManifest>) -> Self {
        Self {
            on: on
                .into_iter()
                .map(|m| (m.id.clone(), m.version.clone()))
                .collect(),
            off: BTreeSet::new(),
        }
    }

    /// Turns toggle `option` of `addon` off for this build, whatever the profile holds.
    pub fn force_off(&mut self, addon: &str, option: &str) {
        self.off.insert((addon.to_owned(), option.to_owned()));
    }

    /// The installed addons the profile has on.
    pub fn of(profile: &Profile, installed: &BTreeMap<String, AddonManifest>) -> Self {
        Self::new(profile.enabled().filter_map(|id| installed.get(id)))
    }

    pub fn has(&self, need: &AddonNeed) -> bool {
        self.on
            .get(&need.id)
            .is_some_and(|v| crate::addons::version::satisfies(&need.version, v))
    }

    /// The first addon the option needs that is off, or on at a version out of its range.
    pub fn missing<'a>(&self, o: &'a AddonOption) -> Option<&'a AddonNeed> {
        o.needs.iter().find(|n| !self.has(n))
    }

    /// The option's value in a build: the profile's, or off while an addon it needs is off or the build
    /// turned it off.
    pub fn value(&self, profile: &Profile, m: &AddonManifest, o: &AddonOption) -> Value {
        match self.missing(o).is_some() || self.off.contains(&(m.id.clone(), o.id.clone())) {
            true => Value::Bool(false),
            false => profile.option(m, o),
        }
    }

    /// Only filter the launcher's displayed rows. Static 'hidden' is game-only.
    pub fn visible_options<'a>(&self, profile: &Profile, m: &'a AddonManifest) -> Vec<&'a AddonOption> {
        let all = || m.options.iter().collect();
        if m.options.iter().all(|o| o.visible_when.is_always()) {
            return all();
        }
        let Ok(tests) = swofty_addon::option::visibility_tests(&m.options) else {
            // Invalid conditions have already been rejected at manifest load.
            return all();
        };
        let current: Vec<_> = m
            .options
            .iter()
            .map(|o| o.index(&self.value(profile, m, o)))
            .collect();
        m.options
            .iter()
            .zip(tests)
            .filter_map(|(o, checks)| {
                (!o.visible_when.is_never()
                    && checks
                        .iter()
                        .all(|test| current[test.source].is_some_and(|state| test.matches(state))))
                .then_some(o)
            })
            .collect()
    }
}

pub fn djb2(s: &str) -> u32 {
    s.bytes()
        .fold(5381u32, |h, b| h.wrapping_mul(33).wrapping_add(u32::from(b)))
}
