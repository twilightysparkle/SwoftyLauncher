//! F1 25's HUD layout file, which the game keeps in the player's Documents folder, not in its own.

use std::path::{Path, PathBuf};

use super::collect::Collector;
use crate::addons::settings::djb2;
use crate::store::Store;

pub(super) const ENTRY: &str = "hud_customisation/hud_customisation.xml";
pub(super) const CAP: u64 = 1 << 20;
const IN_DOCUMENTS: &str = "My Games/F1 25/hud_customisation/hud_customisation.xml";
/// Every screen layout has speed dials of its own, keyed by `djb2(layout + component)`.
const LAYOUTS: [&str; 5] = ["race", "qualifying", "practice", "time_trial", "elimination"];
const DIAL_F1: &str = "dial_f1";
const LINKED: [&str; 3] = ["dial_f2", "dial_f1_om_xm", "dial_f2_26"];

pub(super) fn find(store: &Store, game: Option<&Path>) -> Option<PathBuf> {
    documents(store, game)
        .into_iter()
        .map(|d| d.join(IN_DOCUMENTS))
        .find(|p| !matches!(p.symlink_metadata(), Err(e) if e.kind() == std::io::ErrorKind::NotFound))
}

/// Takes the file in the bundle whole, or says in what was left out why it isn't there. A link isn't followed.
pub(super) fn take(c: &mut Collector, from: &Path) {
    let limit = CAP.min(c.budget());
    match from.symlink_metadata() {
        Err(e) => c.skipped.push(format!("{ENTRY}: {e}")),
        Ok(m) if !m.is_file() => c.skipped.push(format!("{ENTRY}: a link or not a file")),
        Ok(m) if m.len() > limit => c.skipped.push(format!(
            "{ENTRY}: too big to send ({} bytes, limit {limit})",
            m.len()
        )),
        Ok(_) => {
            let skipped = c.skipped.len();
            c.file_capped(ENTRY.into(), from, None, CAP);
            if !c.has(ENTRY) && c.skipped.len() == skipped {
                c.skipped.push(format!("{ENTRY}: collecting ran out of time"));
            }
        }
    }
}

/// Windows' own Documents folder, which OneDrive may have moved.
#[cfg(windows)]
fn documents(_: &Store, _: Option<&Path>) -> Vec<PathBuf> {
    use crate::platform::registry;

    registry::read(
        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders",
        registry::Ask::default(),
    )
    .and_then(|k| k.text("Personal"))
    .map(PathBuf::from)
    .into_iter()
    .collect()
}

/// The Documents folders in the prefix the game runs in: Steam's for this copy, else the EA app's.
#[cfg(not(windows))]
fn documents(store: &Store, game: Option<&Path>) -> Vec<PathBuf> {
    use crate::platform::steam;

    let steam = game
        .and_then(|g| steam::copy_in(crate::STEAM_APP_ID, g, &steam::steam_roots()))
        .and_then(|i| i.prefix());
    let ea = store
        .config()
        .launch
        .ea_prefix
        .as_deref()
        .and_then(crate::platform::ea_app::prefix_user_reg)
        .and_then(|reg| reg.parent().map(Path::to_path_buf));
    steam
        .into_iter()
        .chain(ea)
        .flat_map(|pfx| {
            std::fs::read_dir(pfx.join("drive_c/users"))
                .into_iter()
                .flatten()
                .flatten()
                .map(|user| user.path().join("Documents"))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// What to say about the file: speed dials the game links to `dial_f1` that differ from it in visibility or
/// opacity, or that it can't be read.
pub(super) fn check(xml: &str) -> Option<String> {
    let unread = || Some("couldn't be read as a HUD layout file, speed dials not checked".to_owned());
    let Ok(doc) = roxmltree::Document::parse(xml.trim_start_matches('\u{feff}')) else {
        return unread();
    };
    if !doc.root_element().has_tag_name("HudConfigSets") {
        return unread();
    }
    let mut split = Vec::new();
    for set in doc.descendants().filter(|n| n.has_tag_name("HudConfigSet")) {
        let state = |layout: &str, component: &str| {
            let key = djb2(&format!("{layout}{component}"));
            let e = set.descendants().find(|n| {
                n.has_tag_name("HudElement") && n.attribute("key").and_then(|k| k.parse().ok()) == Some(key)
            })?;
            let on = e.attribute("enabled")? == "true";
            let opacity: f32 = e.attribute("opacity")?.parse().ok()?;
            Some((on, opacity))
        };
        let text = |(on, opacity): (bool, f32)| format!("{} at {opacity:.2}", if on { "on" } else { "off" });
        for layout in LAYOUTS {
            let Some(lead) = state(layout, DIAL_F1) else {
                continue;
            };
            let differ: Vec<String> = LINKED
                .iter()
                .filter_map(|&name| {
                    let at = state(layout, name)?;
                    (at.0 != lead.0 || (at.1 - lead.1).abs() > 0.001).then(|| format!("{name} {}", text(at)))
                })
                .collect();
            if !differ.is_empty() {
                split.push(format!(
                    "{layout}: {DIAL_F1} {}, but {}",
                    text(lead),
                    differ.join(", ")
                ));
            }
        }
    }
    (!split.is_empty()).then(|| format!("linked speed dials differ: {}", split.join("; ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(dials: &[(u32, bool, &str)]) -> String {
        let elements: String = dials
            .iter()
            .map(|(key, on, opacity)| {
                format!(r#"<HudElement key="{key}" enabled="{on}" opacity="{opacity}" scale="1.000000" />"#)
            })
            .collect();
        format!("<HudConfigSet><HudElements>{elements}</HudElements></HudConfigSet>")
    }

    fn file(sets: &[String]) -> String {
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" ?>\n<HudConfigSets version=\"1\">{}</HudConfigSets>",
            sets.concat()
        )
    }

    #[test]
    fn the_keys_are_the_games() {
        assert_eq!(djb2("racedial_f1"), 647083312);
        assert_eq!(djb2("racedial_f2"), 647083313);
        assert_eq!(djb2("time_trialdial_f1"), 1952319071);
    }

    #[test]
    fn dials_alike_say_nothing() {
        let alike = set(&[
            (647083312, true, "1.000000"),
            (647083313, true, "1.000000"),
            (1952319071, false, "1.000000"),
            (1952319072, false, "1.000000"),
        ]);
        assert_eq!(check(&file(&[alike])), None);
        assert_eq!(check(&file(&[set(&[(647083313, false, "0.000000")])])), None);
    }

    #[test]
    fn a_file_that_cant_be_read_says_so() {
        for xml in ["<HudConfigSets", "", "<Other />"] {
            assert!(check(xml).unwrap().starts_with("couldn't be read"), "{xml}");
        }
    }

    #[test]
    fn a_dial_off_or_see_through_on_its_own_is_named_with_its_layout() {
        let split = set(&[
            (647083312, true, "1.000000"),
            (647083313, false, "1.000000"),
            (1952319071, true, "1.000000"),
            (383200926, true, "1.000000"),
            (2199815463, true, "0.000000"),
        ]);
        assert_eq!(
            check(&file(&[split])).unwrap(),
            "linked speed dials differ: race: dial_f1 on at 1.00, but dial_f2 off at 1.00; \
             time_trial: dial_f1 on at 1.00, but dial_f2_26 on at 0.00"
        );
    }
}
