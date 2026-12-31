//! The careers a profile can't load as they were saved, and the Play lines that say why.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use super::rows::{added_ids, records_rows};
use super::{Career, CareerAddon, is_guess, is_proven, label_of, only_dates};
use crate::manifest::AddonManifest;
use crate::stdlib::range::Range;

/// What a career needs that profile `order` doesn't have on: one line per addon, empty when it
/// loads in that profile. An addon recorded only because it was on ([`ROWS_WHY`], [`TRACK_WHY`]) is
/// not a need.
pub fn missing(c: &Career, order: &[String], installed: &BTreeMap<String, AddonManifest>) -> Vec<String> {
    let mut out = Vec::new();
    for a in c.addons.iter().filter(|a| !is_guess(a)) {
        let name = installed
            .get(&a.id)
            .map_or(a.id.clone(), |m| format!("{} ({})", m.name, a.id));
        let range = a
            .need
            .as_deref()
            .and_then(|n| Range::parse(n).ok())
            .unwrap_or_else(Range::any);
        match installed.get(&a.id) {
            None => out.push(format!("needs {name}, which isn't installed")),
            Some(_) if !order.contains(&a.id) => out.push(format!("needs {name}, which is off")),
            Some(m) if !range.matches(&m.version) => {
                out.push(format!("needs {name} {range}, and {} is installed", m.version))
            }
            Some(_) => {}
        }
    }
    out
}

/// The careers of `list` in the save `profile` boots: the ones made under a profile that boots the
/// same save (its own launcher save, or the shared Steam save), and the ones with no profile yet.
/// Finding a profile's save looks for the game's copies, which on Windows runs `reg query` several
/// times, so it is done only for the careers of other profiles.
pub fn in_save_of<'a>(list: &'a [Career], data: &Path, profile: &str) -> Vec<&'a Career> {
    let source = |p: &str| crate::saves::vault::Location::source_of_profile(data, p);
    let mut mine: Option<Option<String>> = None;
    let mut sources: BTreeMap<&str, Option<String>> = BTreeMap::new();
    list.iter()
        .filter(|c| match c.profile.as_deref() {
            None => true,
            Some(p) if p == profile => true,
            Some(p) => {
                let mine = mine.get_or_insert_with(|| source(profile));
                *sources.entry(p).or_insert_with(|| source(p)) == *mine
            }
        })
        .collect()
}

/// The Play stop for careers with ids above the stock rows and no owner [`settle_rows`] could name:
/// no addon the install has ids for provides the row. Names the installed database addons that are
/// off as the ones to try. `None` when every career names its owners.
pub fn unowned_line(
    list: &[Career],
    order: &[String],
    installed: &BTreeMap<String, AddonManifest>,
    owners: &BTreeSet<String>,
    stock_max: &BTreeMap<String, i64>,
) -> Option<String> {
    let careers: Vec<&str> = list
        .iter()
        .filter(|c| !c.is_gone() && !records_rows(c) && !added_ids(c, stock_max).is_empty())
        .map(|c| {
            if c.label.is_empty() {
                c.career.as_str()
            } else {
                c.label.as_str()
            }
        })
        .collect();
    if careers.is_empty() {
        return None;
    }
    let off: Vec<String> = owners
        .iter()
        .filter(|id| !order.contains(id))
        .filter_map(|id| installed.get(id).map(|m| m.name.clone()))
        .collect();
    let shown = careers.iter().take(3).copied().collect::<Vec<_>>().join("; ");
    let more = careers.len().saturating_sub(3);
    let more = if more > 0 {
        format!("; {more} more")
    } else {
        String::new()
    };
    let try_on = if off.is_empty() {
        String::new()
    } else {
        format!(
            " Addons that are off: {}.",
            off.iter().take(6).cloned().collect::<Vec<_>>().join(", ")
        )
    };
    Some(format!(
        "{} in your save {} a team, car or driver that no installed addon provides ({shown}{more}). \
         Turn on the addons those careers were made with and press Play, or restore a save from before \
         in Profiles > Saves.{try_on}",
        match careers.len() {
            1 => "1 career".to_owned(),
            n => format!("{n} careers"),
        },
        if careers.len() == 1 { "uses" } else { "use" },
    ))
}

/// The addons `is` picks that are off or not installed in profile `order`, as `name (off)`, and the careers
/// that name them. An addon recorded only because it was on, a career gone from the save and a record no save
/// slot backs raise nothing. `None` when no such addon is missing.
fn without<'a>(
    list: &'a [Career],
    order: &[String],
    installed: &BTreeMap<String, AddonManifest>,
    is: fn(&CareerAddon) -> bool,
) -> Option<(Vec<String>, Vec<&'a str>)> {
    let mut addons: BTreeMap<&str, String> = BTreeMap::new();
    let mut careers: Vec<&str> = Vec::new();
    for c in list.iter().filter(|c| !c.is_gone() && c.in_slots()) {
        let gone: Vec<&CareerAddon> = c
            .addons
            .iter()
            .filter(|a| is(a))
            .filter(|a| !order.contains(&a.id) || !installed.contains_key(&a.id))
            .collect();
        if gone.is_empty() {
            continue;
        }
        for a in gone {
            let name = installed.get(&a.id).map_or(a.id.clone(), |m| m.name.clone());
            let state = if installed.contains_key(&a.id) {
                "off"
            } else {
                "not installed"
            };
            addons.insert(&a.id, format!("{name} ({state})"));
        }
        careers.push(label_of(c));
    }
    (!addons.is_empty()).then(|| (addons.into_values().collect(), careers))
}

/// How many careers there are, for the start of a Play line.
fn count(careers: &[&str]) -> String {
    match careers.len() {
        1 => "1 career".to_owned(),
        n => format!("{n} careers"),
    }
}

/// The first few careers, and how many more there are.
fn first_few(careers: &[&str]) -> String {
    let shown = careers.iter().take(3).copied().collect::<Vec<_>>().join("; ");
    match careers.len().saturating_sub(3) {
        0 => shown,
        more => format!("{shown}; {more} more"),
    }
}

/// The Play stop for careers whose own rows come from an addon that is off or not installed in
/// profile `order`: the career's team, car or driver ([`OWN_WHY`]) or its My Team car ([`CAR_WHY`]).
pub fn stop_line(
    list: &[Career],
    order: &[String],
    installed: &BTreeMap<String, AddonManifest>,
) -> Option<String> {
    let (addons, careers) = without(list, order, installed, is_proven)?;
    let it = if addons.len() == 1 { "it" } else { "them" };
    let one = careers.len() == 1;
    Some(format!(
        "{} in your save {} a team, car or driver from {} ({}). Without {it}, {} may not \
         load, or may load with a stock car in its place. Turn {it} back on and press Play, or restore a \
         save from before in Profiles > Saves.",
        count(&careers),
        if one { "uses" } else { "use" },
        addons.join(", "),
        first_few(&careers),
        if one { "that career" } else { "those careers" },
    ))
}

/// The Play stop for careers whose driver wears a look ([`CareerAddon::look`]) from an addon that is off or not
/// installed in profile `order`: the game crashes when it shows a driver whose look it doesn't have.
pub fn look_line(
    list: &[Career],
    order: &[String],
    installed: &BTreeMap<String, AddonManifest>,
) -> Option<String> {
    let (addons, careers) = without(list, order, installed, |a| a.look)?;
    let it = if addons.len() == 1 { "it" } else { "them" };
    let one = careers.len() == 1;
    Some(format!(
        "{} in your save {} a driver look from {} ({}). Without {it}, the game may crash when you open {}. \
         Install {it} if needed, turn {it} on and press Play.",
        count(&careers),
        if one { "uses" } else { "use" },
        addons.join(", "),
        first_few(&careers),
        if one { "that career" } else { "those careers" },
    ))
}

/// The addons of the looks ([`CareerAddon::look`]) career `c` wears that are off or not installed in profile `order`. None
/// for a career that is gone from the save.
pub fn missing_looks<'a>(
    c: &'a Career,
    order: &[String],
    installed: &BTreeMap<String, AddonManifest>,
) -> Vec<&'a str> {
    if c.is_gone() || !c.in_slots() {
        return Vec::new();
    }
    c.addons
        .iter()
        .filter(|a| a.look && (!order.contains(&a.id) || !installed.contains_key(&a.id)))
        .map(|a| a.id.as_str())
        .collect()
}

/// The addons of the drivers on career `c`'s grid (the index's `grid`, which the core writes) that are off or not
/// installed in profile `order`. None for a career that is gone from the save.
pub fn missing_grid<'a>(
    c: &'a Career,
    order: &[String],
    installed: &BTreeMap<String, AddonManifest>,
) -> Vec<&'a str> {
    if c.is_gone() || !c.in_slots() {
        return Vec::new();
    }
    c.extra
        .get("grid")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(serde_json::Value::as_str)
        .filter(|id| !order.iter().any(|on| on == id) || !installed.contains_key(*id))
        .collect()
}

/// The careers in `list` that need `addon` and are still in the save: the careers turning `addon` off
/// would stop from loading as they were saved. An addon recorded only because it was on is not needed.
pub fn needing<'a>(list: &'a [Career], addon: &str) -> Vec<&'a Career> {
    list.iter()
        .filter(|c| !c.is_gone() && c.in_slots())
        .filter(|c| c.addons.iter().any(|a| a.id == addon && !is_guess(a)))
        .collect()
}

/// The names of the addons career `c` lacks in profile `order` when all it lacks is addons it needs for its race
/// dates.
fn dates_without(
    c: &Career,
    order: &[String],
    installed: &BTreeMap<String, AddonManifest>,
) -> Option<Vec<String>> {
    let mut names = Vec::new();
    for a in c.addons.iter().filter(|a| !is_guess(a)) {
        let m = installed.get(&a.id);
        if m.is_some() && order.contains(&a.id) {
            let range = a.need.as_deref().and_then(|n| Range::parse(n).ok());
            if range.is_some_and(|r| m.is_some_and(|m| !r.matches(&m.version))) {
                return None;
            }
        } else if only_dates(a) {
            names.push(m.map_or(a.id.clone(), |m| m.name.clone()));
        } else {
            return None;
        }
    }
    (!names.is_empty()).then_some(names)
}

/// The Play line for the careers that load in profile `order` and lose their race dates.
pub fn dates_line(
    list: &[Career],
    order: &[String],
    installed: &BTreeMap<String, AddonManifest>,
) -> Option<String> {
    let mut addons = BTreeSet::new();
    let mut careers = Vec::new();
    for c in list.iter().filter(|c| !c.is_gone() && c.in_slots()) {
        if let Some(names) = dates_without(c, order, installed) {
            addons.extend(names);
            careers.push(label_of(c));
        }
    }
    if careers.is_empty() {
        return None;
    }
    let addons = addons.into_iter().collect::<Vec<_>>().join(", ");
    Some(match careers.as_slice() {
        [career] => {
            format!("{career} may lose race dates without {addons}, and saving makes that permanent.")
        }
        _ => format!(
            "{} careers may lose race dates without {addons}: {}. Saving makes that permanent.",
            careers.len(),
            first_few(&careers),
        ),
    })
}

/// The one Play line for the careers that won't load in profile `order`: how many, and the first
/// few with the addon each needs. `None` when every career loads.
pub fn play_line(
    list: &[Career],
    order: &[String],
    installed: &BTreeMap<String, AddonManifest>,
) -> Option<String> {
    let short: Vec<(&Career, Vec<String>)> = list
        .iter()
        .filter(|c| !c.is_gone() && c.in_slots() && dates_without(c, order, installed).is_none())
        .map(|c| (c, missing(c, order, installed)))
        .filter(|(_, m)| !m.is_empty())
        .collect();
    if short.is_empty() {
        return None;
    }
    let shown = short
        .iter()
        .take(3)
        .map(|(c, m)| {
            let name = if c.label.is_empty() {
                c.career.as_str()
            } else {
                c.label.as_str()
            };
            format!("{name} {}", m[0])
        })
        .collect::<Vec<_>>()
        .join("; ");
    let more = short.len().saturating_sub(3);
    let more = if more > 0 {
        format!("; {more} more")
    } else {
        String::new()
    };
    Some(format!(
        "{} won't load in this profile: {shown}{more}",
        match short.len() {
            1 => "1 career".to_owned(),
            n => format!("{n} careers"),
        }
    ))
}
