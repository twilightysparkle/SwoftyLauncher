//! The Share Car Setup row of the Time Trial team select, a copy of the Equal Performance panel in a slot right below
//! it. The core (native/src/core/frontend/share_setup.cpp) shows it in Time Trial only, writes its two lines and
//! keeps the driver's choice; the screen raises REFRESH when it opens and TOGGLE on the row's button.

use std::path::{Path, PathBuf};

use swofty_formats::pkg::{Node, Pkg, Val};

use super::archives::{Added, read_frag};
use super::era::{named, set_layout, template_mut};
use super::node::*;
use super::track_select::raise_on;
use super::{Writer, check, hub, idf, track_select_gp, ui_file};
use crate::Result;

pub const SCREEN: &str = "solo_team_select";
pub const ROW: &str = "share_setup";
pub const KEY: &str = "share_setup_key";
pub const SLOT: &str = "share_setup_info";
pub const STOCK_SCENE: &str = "eaid://ui_package/art/screens/team_select/team_select.idf";
pub const SCENE: &str = "eaid://ui_package/art/screens/team_select/swofty_team_select.idf";
pub const TOOLTIP: &str = "swofty_share_setup";
pub const TOOLTIP_LABEL: &str = "Share Car Setup";
pub const ACTION: &str = "Menu Right Stick Click";
pub const REFRESH: &str = "share_setup_refresh";
pub const TOGGLE: &str = "share_setup_toggle";
pub const SHOWN: &str = "#ui_menu_data.swofty.share_setup_shown";
pub const TITLE: &str = "#ui_menu_data.swofty.share_setup_title";
pub const TEXT: &str = "#ui_menu_data.swofty.share_setup_text";
pub const TITLE_NO: &str = "Share Car Setup: No";
pub const TEXT_NO: &str = "Your setup will be hidden from other drivers.";

const BANNER: &str = "banner";
const BANNER_KEY: &str = "equal_performance_toggle";
const BANNER_SLOT: &str = "ecp_info";
const STACKER: &str = "panel_stacker";
const SLOT_GUID: &str = "7c1d2b0e-5a35-4f0f-9f0c-3f9b1f6d2a11";

/// The row's entries in `ui_menu_data.swofty`, as they are until the core fills them: hidden, and not shared.
pub fn state() -> Vec<(String, Node)> {
    vec![
        (
            "share_setup_shown".to_owned(),
            uidb_var("share_setup_shown", "bool", boolv(false)),
        ),
        (
            "share_setup_title".to_owned(),
            uidb_var("share_setup_title", "uistring", s(TITLE_NO)),
        ),
        (
            "share_setup_text".to_owned(),
            uidb_var("share_setup_text", "uistring", s(TEXT_NO)),
        ),
    ]
}

pub fn has_row(ui: &[u8]) -> Result<bool> {
    let mut doc = Pkg::parse(ui)?;
    let screen = template_mut(doc.root.o_mut()?, SCREEN)?;
    Ok(screen
        .slot(CHILDREN)?
        .iter()
        .any(|k| k.is_node() && k.name() == ROW))
}

fn line(row: &mut Node, label: &str, text: &str, path: &str) -> Result<()> {
    let label = row.child_mut(label)?;
    literal_text(label, text)?;
    set_prop(label, "text", prop(s(text), Some(path)))
}

fn row(banner: &Node) -> Result<Node> {
    let mut row = clone_node(banner, SCREEN, ROW)?;
    set_layout(&mut row, &[SLOT])?;
    row.slot_mut(COMMANDS)?.clear();
    set_prop(&mut row, "visible", prop(boolv(false), Some(SHOWN)))?;
    line(&mut row, "banner_title", TITLE_NO, TITLE)?;
    line(&mut row, "banner_subtitle", TEXT_NO, TEXT)?;
    set_prop(row.child_mut("ecp_icon")?, "visible", prop(boolv(false), None))?;
    let tip = row.child_mut("tooltip_icon")?;
    set_prop(tip, "visible", prop(boolv(false), Some(SHOWN)))?;
    set_prop(tip, "tooltipsName", prop(s(TOOLTIP), None))?;
    fix_ids(&mut row, Some(SCREEN));
    Ok(row)
}

fn key(stock: &Node) -> Result<Node> {
    let mut key = clone_node(stock, SCREEN, KEY)?;
    set_prop(&mut key, "action_name", prop(s(ACTION), None))?;
    set_prop(&mut key, "enabled", prop(boolv(false), Some(SHOWN)))?;
    let signals = named(&mut key, EVENTS, "eventName", "pressed")?
        .at_mut("signals")?
        .a_mut()?;
    let raise = signals
        .iter_mut()
        .find(|x| canonical(x).contains(BANNER_KEY))
        .ok_or_else(|| err(format!("{SCREEN}.{BANNER_KEY} raises no command")))?;
    *raise = raise_on(SCREEN, TOGGLE, "pressed");
    fix_ids(&mut key, Some(SCREEN));
    Ok(key)
}

/// home_solo.ui's team select with the row after the Equal Performance panel, its button, and REFRESH raised as the
/// screen opens, on the scene SCENE.
pub fn build_ui(data: &[u8]) -> Result<Vec<u8>> {
    if has_row(data)? {
        return Err(err(format!("{SCREEN} already has {ROW}")));
    }
    let mut doc = Pkg::parse(data)?;
    let screen = template_mut(doc.root.o_mut()?, SCREEN)?;
    let row = row(screen.child(BANNER)?)?;
    let key = key(screen.child(BANNER_KEY)?)?;
    for shown in ["been_shown", "onShowCompleted"] {
        named(screen, COMMANDS, "commandName", shown)?
            .at_mut("signals")?
            .a_mut()?
            .insert(0, raise_on(SCREEN, REFRESH, shown));
    }
    hub::on_scene(screen, SCENE)?;
    let kids = screen.slot_mut(CHILDREN)?;
    let at = kids
        .iter()
        .position(|k| k.is_node() && k.name() == BANNER)
        .ok_or_else(|| err(format!("{SCREEN} has no {BANNER}")))?;
    kids.splice(at + 1..at + 1, [row, key]);
    let out = doc.to_bytes()?;
    if Pkg::parse(&out)?.to_bytes()? != out {
        return Err(err(format!("the {SCREEN} with {ROW} does not round-trip")));
    }
    let (_, _, stock) = check::integrity(data)?;
    let (_, _, mut bad) = check::integrity(&out)?;
    bad.retain(|b| !stock.contains(b));
    if !bad.is_empty() {
        return Err(err(format!("{SCREEN}: {}", bad.join("; "))));
    }
    Ok(out)
}

/// SCENE from the stock team select scene: a second Equal Performance panel, SLOT, right after the first in the stack
/// at the top of the screen.
pub fn build_scene(stock: &[u8]) -> Result<Vec<u8>> {
    idf::renamed_scene(stock, STOCK_SCENE, SCENE, |root| {
        let mut slot = idf::detached(idf::expect(root, BANNER_SLOT)?);
        let at = idf::elements(root)
            .into_iter()
            .find(|(_, e)| idf::elem_name(e) == BANNER_SLOT)
            .and_then(|(path, _)| path.strip_suffix(BANNER_SLOT).map(|p| format!("{p}{SLOT}")))
            .ok_or_else(|| err(format!("{STOCK_SCENE} has no path to {BANNER_SLOT}")))?;
        slot.o_mut()?.set("name", s(SLOT));
        idf::set_param(&mut slot, "guid", Val::str(SLOT_GUID))?;
        idf::recompute_ids(&mut slot, &at)?;
        let stack = idf::find_mut(root, STACKER)
            .ok_or_else(|| err(format!("{STOCK_SCENE} has no element {STACKER}")))?;
        let panels = idf::children_mut(stack)?;
        let after = panels
            .iter()
            .position(|p| idf::elem_name(p) == BANNER_SLOT)
            .ok_or_else(|| err(format!("{STACKER} has no {BANNER_SLOT}")))?;
        panels.insert(after + 1, slot);
        Ok(())
    })
}

fn build(src: &Path, ui: &[u8]) -> Result<(Vec<u8>, Added)> {
    let scene = build_scene(&read_frag(src, STOCK_SCENE, 0)?)?;
    Ok((build_ui(ui)?, (SCENE.to_owned(), "UILayout", vec![scene])))
}

/// Adds the row to the home_solo.ui the Grand Prix track select edit built for the archive `rel`. A team select that
/// can't take it stays as it is, with a warning: nothing is shared without the row.
pub(super) fn add(
    input: &dyn Fn(&str) -> PathBuf,
    writer: &Writer,
    rel: &str,
    edit: &mut track_select_gp::Edit,
    warnings: &mut Vec<String>,
) {
    match build(&input(&ui_file(rel)), &edit.ui) {
        Ok((ui, scene)) => {
            edit.ui = ui;
            edit.added.push(scene);
        }
        Err(e) => warnings.push(left_out(writer, rel, &e.to_string())),
    }
}

pub(super) fn left_out(writer: &Writer, rel: &str, why: &str) -> String {
    let whose = [track_select_gp::UI, STOCK_SCENE]
        .into_iter()
        .find_map(|res| writer(&ui_file(rel), res))
        .map_or_else(|| "the game".to_owned(), |addon| addon.to_string());
    format!(
        "ui: the Time Trial team select in {rel}, from {whose}, can't take the Share Car Setup row; it is left out \
         ({why})"
    )
}
