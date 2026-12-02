//! The Time Trial track select as a list of tracks under BASE and ADDON tabs, with the track's preview on the right.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use swofty_formats::erp::ErpFile;
use swofty_formats::pkg::{Node, Pkg, Val, Value};

use super::archives::{Added, ArchiveWriter, read_frag, write_archive_copying};
use super::era::{first_root, set_dbentry, set_layout};
use super::node::*;
use super::{Patch, Writer, check, hub, idf, ui_file};
use crate::{Error, Result};

pub const ARCHIVES: [&str; 2] = ["flow_frontend.erp", "screens/track_select.erp"];
pub const UI: &str = "eaid://ui_package/screens/track_select.ui";
pub const SCENE: &str = "eaid://ui_package/art/screens/track_select/track_select.idf";
pub const GP_ARCHIVE: &str = "flow_frontend.erp";
pub const GP_UI: &str = "eaid://ui_package/screens/home_solo.ui";
pub const GP_FRAGMENT: usize = 1;
pub const STACK: &str =
    "eaid://ui_package/art/components/leaderboards/custom_track_select/custom_track_select_stack.idf";
pub const PILL: &str =
    "eaid://ui_package/art/components/leaderboards/custom_track_select/custom_track_select_pill.idf";
pub const HEADER: &str =
    "eaid://ui_package/art/components/leaderboards/custom_track_select/custom_track_select_header.idf";
pub const TT_STACK: &str =
    "eaid://ui_package/art/components/leaderboards/custom_track_select/swofty_tt_track_stack.idf";
pub const TT_PILL: &str =
    "eaid://ui_package/art/components/leaderboards/custom_track_select/swofty_tt_track_pill.idf";
pub const TT_HEADER: &str =
    "eaid://ui_package/art/components/leaderboards/custom_track_select/swofty_tt_track_header.idf";
pub const SHARED: [&str; 2] = ["persistent.erp", "flow_persistent.erp"];

pub const ROWS: &str = "track_tab_list";
pub const TABS: &str = "track_tabs";
pub const TAB_SELECTION: &str = "selected_track_tab";
pub const EMPTY: &str = "track_tab_empty";
pub const REFRESH: &str = "track_tabs_refresh";
pub const BASE_PRESSED: &str = "track_tab_base";
pub const ADDON_PRESSED: &str = "track_tab_addon";
pub const READY: &str = "track_tab_ready";
pub const EMPTY_TEXT: &str = "No addon tracks installed";
pub const TAB_TEXTS: [&str; 2] = ["BASE", "ADDON"];

pub(super) const SCREEN: &str = "track_select";
const CAROUSEL: &str = "track_select.carousel";
const LIST: &str = "track_select.carousel.carousel";
const GP_GROUP: &str = "solo_track_select.content.track_list";
const GP_LIST: &str = "solo_track_select.content.track_list.rounds_list";
const WEATHER: &str = "track_select.weather";
const PAGES: &str = "track_select.weather.weather_selector.pages";
const WEATHER_AUDIO: &str = "track_select.weather.weather_selector.audio_trigger";
pub const TAB_BAR: &str = "track_tab_bar";
const EMPTY_NODE: &str = "track_tab_empty_state";
pub const TAB_SCENE: &str = "track_tab_navigation";
pub(super) const EMPTY_SCENE: &str = "track_tab_empty_label";
const ROW_KEEP: [&str; 5] = ["round", "flag", "track", "circuit", "icon"];
pub const CIRCUIT: &str = "circuit";
pub const LENGTH: &str = "base_track.stats.CircuitLength_kilometers.value";
const NO_CIRCUIT: &str = "circuit_empty";
const TAB_TOOLTIPS: [&str; 2] = ["tooltip_left", "tooltip_right"];
const WEATHER_CHOICE: &str = "weather.weather_selector.pages.entry_2.is_visible";
const WEATHER_SELECTOR: &str = "track_select.weather.weather_selector";
const TRIGGER_KEYS: [(&str, &str, &str); 2] = [
    ("left", "Menu Trigger Left", "decrement"),
    ("right", "Menu Trigger Right", "increment"),
];
const TRIGGER_TOOLTIPS: [(&str, &str); 2] = [
    ("tooltip_left", "left_page_secondary_big_icon"),
    ("tooltip_right", "right_page_secondary_big_icon"),
];

const LIST_AT: (f64, f64) = (-8.4, 3.3);
const TABS_AT: (f64, f64) = (-8.6, 4.06);
const EMPTY_AT: (f64, f64) = (-8.2, 2.6);
const RIGHT_X: f64 = 1.0;
const WEATHER_Y: f64 = 4.06;
const INSTRUCTION_Y: f64 = 3.5;
const CONTEXTUAL_Y: f64 = 2.84;
const PREVIEW_Y: f64 = 2.3;
const PREVIEW_SCALE: f64 = 1.35;
const ROW_SHIFT: f64 = 0.9;
const LENGTH_X: f64 = 5.68;
const LENGTH_WIDTH: f64 = 2.3;
const LENGTH_GAP: f64 = 0.12;
const LENGTH_STYLE: &str = "17_regular";
pub(super) const ROW_CONTENT: [&str; 4] = [
    "reaction_boundless",
    "reaction_anim_null",
    "transition_fade_content",
    "transition_content",
];
pub(super) const LENGTH_TEXT: &str = "length text";
const GUIDS: [(&str, &str); 3] = [
    (TAB_SCENE, "7c3e9a51-2b4d-4f60-8e1a-5d2c7b9f0e31"),
    (EMPTY_SCENE, "1a8f4c2e-6d3b-4e7a-9c05-b2e4f6a8d142"),
    (LENGTH_TEXT, "5b9d2e70-3c1f-4a86-b7e4-0f6a8c2d9e53"),
];

fn guid(name: &str) -> &'static str {
    GUIDS
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, g)| *g)
        .expect("known guid")
}

fn path(name: &str) -> String {
    format!("{SCREEN}.{name}")
}

fn events_named(n: &Node, name: &str) -> Result<Node> {
    n.slot(EVENTS)?
        .iter()
        .find(|e| {
            e.as_obj()
                .and_then(|o| o.get("eventName"))
                .and_then(Node::as_val)
                .and_then(Val::as_str)
                == Some(name)
        })
        .cloned()
        .ok_or_else(|| err(format!("{}: no {name} event", n.name())))
}

pub(super) fn raise_on(screen: &str, cmd: &str, from: &str) -> Node {
    sig_with(
        screen,
        "raise_command",
        from,
        &[("command", Attr::Map(vec![("name".into(), cmd.into())]))],
    )
}

fn raise(cmd: &str, from: &str) -> Node {
    raise_on(SCREEN, cmd, from)
}

fn gp_node(gp: &Pkg, at: &str) -> Result<Node> {
    let mut all = Vec::new();
    node_paths_of(&gp.root, "", &mut all);
    all.into_iter()
        .find(|(p, _)| p == at)
        .map(|(_, n)| n.clone())
        .ok_or_else(|| err(format!("{GP_UI} has no {at}")))
}

fn from_gp(gp: &Pkg, name: &str) -> Result<Node> {
    let mut n = gp_node(gp, &format!("{GP_GROUP}.{name}"))?;
    rename_refs(&mut n, GP_GROUP, CAROUSEL);
    fix_ids(&mut n, Some(CAROUSEL));
    Ok(n)
}

pub fn has_tabs(ui: &[u8]) -> Result<bool> {
    let mut doc = Pkg::parse(ui)?;
    let screen = first_screen(&mut doc)?;
    Ok(screen
        .slot(CHILDREN)?
        .iter()
        .any(|k| k.is_node() && k.name() == TAB_BAR))
}

pub fn taken(ui: &[u8], scene: &[u8]) -> Result<bool> {
    Ok(has_tabs(ui)? || idf::find(first_root(&Pkg::parse(scene)?)?, TAB_SCENE).is_some())
}

/// Points `label` at the localised circuit length at `path`.
pub(super) fn length_label(label: &mut Node, path: &str) -> Result<()> {
    set_prop(
        label,
        "text",
        obj(vec![
            ("value", s("")),
            ("dbentry", s(path)),
            ("isloctag", boolv(true)),
        ]),
    )?;
    set_prop_value(label, "localise", Val::bool(true))
}

/// Points the row `content` (at `at`)'s circuit name at `circuit` and hides its " - " while that is empty; `named`
/// runs when it isn't.
pub(super) fn circuit_label(content: &mut Node, at: &str, circuit: &str, named: Vec<Node>) -> Result<()> {
    let replacement = content
        .child_mut("circuit")?
        .props_mut()?
        .at_mut("text")?
        .o_mut()?
        .at_mut("replacements")?
        .o_mut()?
        .at_mut("circuit")?
        .o_mut()?;
    set_str(replacement, "dbentry", circuit)?;
    let check = format!("{at}.{NO_CIRCUIT}");
    content.slot_mut(CHILDREN)?.push(svcd_node(
        NO_CIRCUIT,
        *b"stri",
        "",
        circuit,
        vec![
            event("yes", vec![sig(&format!("{at}.circuit"), "hide", "yes")]),
            event("no", named),
        ],
    ));
    for pin in ["register", "query"] {
        wire_command(content, "on_initialise", &check, pin)?;
    }
    Ok(())
}

fn row(entry: &mut Node) -> Result<()> {
    let at = format!("{LIST}.{}.content", entry.name());
    let content = entry.child_mut("content")?;
    content
        .slot_mut(CHILDREN)?
        .retain(|k| !k.is_node() || ROW_KEEP.contains(&k.name()));
    let round = content.child_mut("round")?;
    length_label(round, LENGTH)?;
    set_bool(round, "visible", true)?;
    let flag = content.child_mut("flag")?;
    set_dbentry(flag, "textureOverride", "textures.flag_rectangle_small")?;
    set_bool(flag, "visible", true)?;
    let track = content.child_mut("track")?;
    set_dbentry(track, "text", "title")?;
    set_bool(track, "visible", true)?;
    set_prop_value(track, "localise", Val::bool(true))?;
    set_bool(content.child_mut("icon")?, "visible", false)?;
    content.slot_mut(CHILDREN)?.extend([
        hidden("arrows", &["toggles"]),
        hidden("next_label", &["next_track_text"]),
    ]);
    let shown = vec![sig(&format!("{at}.circuit"), "show", "no")];
    circuit_label(content, &at, CIRCUIT, shown)
}

fn rows(gp: &Pkg, stock: &Node) -> Result<Node> {
    let mut list = gp_node(gp, GP_LIST)?;
    rename_refs(&mut list, GP_LIST, LIST);
    rename_refs(&mut list, GP_GROUP, CAROUSEL);
    rename(&mut list, "carousel")?;
    set_bool(&mut list, "handleInput", true)?;
    set_bool(&mut list, "canPressSelect", true)?;
    set_bool(&mut list, "canPressBack", true)?;
    for key in ["data", "dataContext"] {
        set_dbentry(&mut list, key, ROWS)?;
    }
    set_dbentry(&mut list, "selection", "selected_track")?;
    let events = ["selectedPressed", "backPressed", "valueChanged"]
        .into_iter()
        .map(|e| events_named(stock, e))
        .collect::<Result<Vec<_>>>()?;
    add_events(&mut list, events)?;
    for entry in list.slot_mut(CHILDREN)? {
        if entry.is_node() && entry.type_code() == "UILE" {
            row(entry)?;
        }
    }
    fix_ids(&mut list, Some(CAROUSEL));
    Ok(list)
}

fn header(gp: &Pkg) -> Result<Node> {
    let mut h = from_gp(gp, "header")?;
    set_bool(h.child_mut("round_title")?, "visible", false)?;
    Ok(h)
}

pub(super) fn tab_bar(weather: &Node, screen: &str) -> Result<Node> {
    let mut bar = weather.clone();
    rename_refs(&mut bar, WEATHER, &format!("{screen}.{TAB_BAR}"));
    rename_refs(&mut bar, SCREEN, screen);
    rename(&mut bar, TAB_BAR)?;
    set_layout(&mut bar, &[TAB_SCENE])?;
    let selector = bar.child_mut("weather_selector")?;
    selector.props_mut()?.drop_key("dataContext");
    for tip in TAB_TOOLTIPS {
        set_bool(selector.child_mut(tip)?, "visible", true)?;
    }
    let pages = selector.child_mut("pages")?;
    for key in ["data", "dataContext"] {
        set_dbentry(pages, key, TABS)?;
    }
    set_dbentry(pages, "selection", TAB_SELECTION)?;
    for ((entry, text), cmd) in ["entry_1", "entry_2"]
        .into_iter()
        .zip(TAB_TEXTS)
        .zip([BASE_PRESSED, ADDON_PRESSED])
    {
        let e = pages.child_mut(entry)?;
        e.slot_mut(CHILDREN)?
            .retain(|k| !k.is_node() || !matches!(k.name(), "is_visible" | "is_enabled"));
        literal_text(e.child_mut("title")?, text)?;
        set_bool(e.child_mut("icon")?, "visible", false)?;
        add_events(
            e,
            vec![event(
                "entryHighlighted",
                vec![raise_on(screen, cmd, "entryHighlighted")],
            )],
        )?;
    }
    fix_ids(&mut bar, Some(screen));
    Ok(bar)
}

/// Points a copy of the weather bar's prompts at the LT/RT icons.
pub(super) fn trigger_prompts(selector: &mut Node) -> Result<()> {
    for (tip, name) in TRIGGER_TOOLTIPS {
        set_prop_value(selector.child_mut(tip)?, "tooltipsName", Val::str(name))?;
    }
    Ok(())
}

/// Two key listeners copied from `stock` under `screen`, `{prefix}_trigger_left` and `_right`, that step the list
/// `pages` back and forth on LT and RT with the bar's `audio` tab sound.
pub(super) fn trigger_keys(
    stock: &Node,
    screen: &str,
    prefix: &str,
    pages: &str,
    audio: &str,
) -> Result<Vec<Node>> {
    TRIGGER_KEYS
        .into_iter()
        .map(|(side, action, pin)| {
            let mut k = clone_node(stock, screen, &format!("{prefix}_trigger_{side}"))?;
            set_bool(&mut k, "enabled", true)?;
            set_prop_value(&mut k, "action_name", Val::str(action))?;
            *k.slot_mut(EVENTS)? = vec![event(
                "pressed",
                vec![sig(pages, pin, "pressed"), sig(audio, "tab", "pressed")],
            )];
            fix_ids(&mut k, Some(screen));
            Ok(k)
        })
        .collect()
}

fn weather_keys(screen: &mut Node) -> Result<Vec<Node>> {
    let pages = screen.find_mut("weather.weather_selector.pages")?;
    set_bool(pages, "handleInput", false)?;
    trigger_prompts(screen.find_mut("weather.weather_selector")?)?;
    let tips = |pin: &str, from: &str| -> Vec<Node> {
        TRIGGER_TOOLTIPS
            .iter()
            .map(|(tip, _)| sig(&format!("{WEATHER_SELECTOR}.{tip}"), pin, from))
            .collect()
    };
    add_events(
        screen.find_mut(WEATHER_CHOICE)?,
        vec![event("yes", tips("show", "yes")), event("no", tips("hide", "no"))],
    )?;
    trigger_keys(
        screen.child("leaderboard_pressed")?,
        SCREEN,
        "weather",
        PAGES,
        WEATHER_AUDIO,
    )
}

pub(super) fn empty_state(instruction: &Node, screen: &str, text: &str) -> Result<Node> {
    let mut e = clone_node(instruction, screen, EMPTY_NODE)?;
    set_layout(&mut e, &[EMPTY_SCENE])?;
    set_prop(&mut e, "visible", prop(boolv(false), Some(EMPTY)))?;
    literal_text(e.child_mut("label_instruction")?, text)?;
    fix_ids(&mut e, Some(screen));
    Ok(e)
}

pub(super) fn prune(n: &mut Node, screen: &str, have: &BTreeSet<String>) -> Result<()> {
    if !n.is_node() {
        return Ok(());
    }
    for slot in [COMMANDS, EVENTS] {
        for e in n.slot_mut(slot)? {
            let Some(Node::Arr(sigs)) = e.as_obj_mut().and_then(|o| o.get_mut("signals")) else {
                continue;
            };
            sigs.items.retain(|s| {
                let to = s
                    .as_obj()
                    .and_then(|o| o.get("to_object_name"))
                    .and_then(Node::as_val)
                    .and_then(Val::as_str)
                    .unwrap_or_default();
                !to.starts_with(&format!("{screen}.")) || have.contains(to)
            });
        }
    }
    for c in n.slot_mut(CHILDREN)? {
        prune(c, screen, have)?;
    }
    Ok(())
}

/// track_select.ui with the carousel turned into a vertical list of the tracks of one tab (the Grand Prix screen's
/// rows, over the core's `track_tab_list`), a BASE / ADDON tab bar on LB/RB over the list (a copy of the weather bar,
/// over `track_tabs`), the weather bar on LT/RT and an empty-tab line. Every new node raises its own command for the
/// core; selecting and confirming a track stay the stock `selected_track_changed` and `select_pressed`.
pub fn build_ui(data: &[u8], gp: &[u8]) -> Result<Vec<u8>> {
    let mut doc = Pkg::parse(data)?;
    if doc.to_bytes()? != data {
        return Err(err(format!("{UI} does not round-trip")));
    }
    if has_tabs(data)? {
        return Err(err(format!("{SCREEN} already has {TAB_BAR}")));
    }
    let gp = Pkg::parse(gp)?;
    let screen = first_screen(&mut doc)?;
    if screen.name() != SCREEN {
        return Err(err(format!(
            "{UI}: the first screen is {}, not {SCREEN}",
            screen.name()
        )));
    }
    let carousel = screen.child("carousel")?;
    let list = rows(&gp, carousel.child("carousel")?)?;
    let kids = vec![
        header(&gp)?,
        list,
        from_gp(&gp, "scroll_bar")?,
        from_gp(&gp, "audio_trigger")?,
    ];
    *screen.child_mut("carousel")?.slot_mut(CHILDREN)? = kids;
    let bar = tab_bar(screen.child("weather")?, SCREEN)?;
    let keys = weather_keys(screen)?;
    let empty = empty_state(screen.child("screen_instruction")?, SCREEN, EMPTY_TEXT)?;
    let at = screen
        .slot(CHILDREN)?
        .iter()
        .position(|k| k.is_node() && k.name() == "weather")
        .ok_or_else(|| err(format!("{SCREEN} has no weather")))?;
    let kids = screen.slot_mut(CHILDREN)?;
    kids.insert(at + 1, bar);
    kids.extend(keys);
    kids.push(empty);
    let fade = screen.child_mut("fade_on")?;
    let signals = super::era::event_mut(fade, "overrideComplete")?
        .at_mut("signals")?
        .a_mut()?;
    signals.insert(0, raise(REFRESH, "overrideComplete"));
    signals.push(sig(&path(TAB_BAR), "trigger", "overrideComplete"));
    let opened = super::era::event_mut(screen.child_mut("Action")?, "opened_screen")?
        .at_mut("signals")?
        .a_mut()?;
    opened.insert(0, raise(REFRESH, "opened_screen"));
    let mut have = Vec::new();
    node_paths_of(screen, "", &mut have);
    let have: BTreeSet<String> = have.into_iter().map(|(p, _)| p).collect();
    for name in ["carousel", TAB_BAR] {
        prune(screen.child_mut(name)?, SCREEN, &have)?;
    }
    let out = doc.to_bytes()?;
    if Pkg::parse(&out)?.to_bytes()? != out {
        return Err(err(format!("the patched {UI} does not round-trip")));
    }
    let (_, _, stock) = check::integrity(data)?;
    let (_, _, mut bad) = check::integrity(&out)?;
    bad.retain(|b| !stock.contains(b));
    if !bad.is_empty() {
        return Err(err(format!("{UI}: {}", bad.join("; "))));
    }
    Ok(out)
}

pub(super) fn local(root: &Node, chain: &[&str]) -> Result<(f64, f64)> {
    let mut at = root;
    let (mut x, mut y) = (0.0, 0.0);
    for name in chain {
        at = idf::expect(at, name)?;
        let p = idf::position(at).unwrap_or_default();
        x += p[0];
        y += p[1];
    }
    Ok((x, y))
}

fn move_to(
    root: &mut Node,
    parents: &[&str],
    name: &str,
    world: (f64, f64),
    scale: Option<f64>,
) -> Result<()> {
    let (px, py) = local(root, parents)?;
    let e = idf::find_mut(root, name).ok_or_else(|| err(format!("the scene has no element {name}")))?;
    let z = idf::position(e).map_or(0.0, |p| p[2]);
    e.o_mut()?.set(
        "position",
        Node::Val(idf::vec3([world.0 - px, world.1 - py, z, 0.0])),
    );
    if let Some(s) = scale {
        scale_to(e, s)?;
    }
    Ok(())
}

/// Scales the scene element `e` by `s` in x and y.
pub(super) fn scale_to(e: &mut Node, s: f64) -> Result<()> {
    e.o_mut()?.set("scale", Node::Val(idf::vec3([s, s, 1.0, 0.0])));
    Ok(())
}

/// Puts `e`, a detached copy of a stock element, under the chain `parents` of `root` as `name` at the scene position
/// `world`, with its own guid and element ids.
pub(super) fn place(
    root: &mut Node,
    parents: &[&str],
    mut e: Node,
    name: &str,
    world: (f64, f64),
) -> Result<()> {
    let (px, py) = local(root, parents)?;
    e.o_mut()?.set("name", s(name));
    idf::set_param(&mut e, "guid", Val::str(guid(name)))?;
    let path: Vec<&str> = parents.iter().copied().chain([name]).collect();
    idf::recompute_ids(&mut e, &path.join("."))?;
    let z = idf::position(&e).map_or(0.0, |p| p[2]);
    e.o_mut()?.set(
        "position",
        Node::Val(idf::vec3([world.0 - px, world.1 - py, z, 0.0])),
    );
    let parent = match parents.last() {
        Some(p) => idf::find_mut(root, p).ok_or_else(|| err(format!("the scene has no element {p}")))?,
        None => root,
    };
    idf::children_mut(parent)?.push(e);
    Ok(())
}

fn copy_of(root: &mut Node, stock: &str, name: &str, world: (f64, f64)) -> Result<()> {
    let e = idf::detached(idf::expect(root, stock)?);
    place(root, &[], e, name, world)
}

/// track_select.idf with the carousel's reference pointed at the Grand Prix screen's track rows on the left, a second
/// tab bar over them, the empty-tab line in the list, and the weather bar, the screen titles and the track's stats and
/// map panel moved to the right.
pub fn build_scene(data: &[u8]) -> Result<Vec<u8>> {
    let mut doc = Pkg::parse(data)?;
    let entry = idf::scenes_mut(&mut doc)?
        .first_mut()
        .ok_or_else(|| err(format!("{SCENE} has no scenes")))?;
    if idf::scene_name(entry) != Some(idf::scene_id(SCENE)) {
        return Err(err(format!("not {SCENE}")));
    }
    let root = entry.o_mut()?.at_mut("scene")?;
    if idf::find(root, TAB_SCENE).is_some() {
        return Err(err(format!("{SCENE} already has {TAB_SCENE}")));
    }
    let carousel = idf::find_mut(root, "carousel").ok_or_else(|| err("the scene has no carousel"))?;
    repoint(carousel, STACK, TT_STACK)?;
    move_to(
        root,
        &["screen_anims", "carousel_anim"],
        "carousel",
        LIST_AT,
        None,
    )?;
    copy_of(root, "tab_navigation", TAB_SCENE, TABS_AT)?;
    copy_of(root, "screen_instruction", EMPTY_SCENE, EMPTY_AT)?;
    move_to(root, &[], "tab_navigation", (RIGHT_X, WEATHER_Y), None)?;
    move_to(root, &[], "screen_instruction", (RIGHT_X, INSTRUCTION_Y), None)?;
    move_to(root, &[], "screen_contextual", (RIGHT_X, CONTEXTUAL_Y), None)?;
    move_to(
        root,
        &["screen_anims", "left_panel"],
        "info_holder",
        (RIGHT_X, PREVIEW_Y),
        Some(PREVIEW_SCALE),
    )?;
    idf::relookup(entry)?;
    let out = doc.to_bytes()?;
    let back = Pkg::parse(&out)?;
    if back.to_bytes()? != out {
        return Err(err(format!("the patched {SCENE} does not round-trip")));
    }
    let mut bad = idf::xref_mismatches(&back)?;
    bad.extend(idf::id_problems(&back)?);
    if !bad.is_empty() {
        return Err(err(format!("{SCENE}: {}", bad.join("; "))));
    }
    Ok(out)
}

fn param_f(e: &Node, name: &str) -> Result<f64> {
    match idf::param(e, name).map(|v| &v.value) {
        Some(Value::Raw(b)) if b.len() == 4 => {
            Ok(f32::from_le_bytes(b[..4].try_into().expect("4 bytes")) as f64)
        }
        _ => Err(err(format!("{} has no float {name}", idf::elem_name(e)))),
    }
}

fn x_of(root: &Node, name: &str) -> Result<f64> {
    Ok(idf::position(idf::expect(root, name)?).map_or(0.0, |p| p[0]))
}

fn set_x(root: &mut Node, name: &str, x: f64) -> Result<()> {
    let e = idf::find_mut(root, name).ok_or_else(|| err(format!("the scene has no element {name}")))?;
    let [_, y, z] = idf::position(e).unwrap_or([0.0; 3]);
    e.o_mut()?.set("position", Node::Val(idf::vec3([x, y, z, 0.0])));
    Ok(())
}

/// The scene x of a row scene's content: the sum of its content chain's positions.
pub(super) fn row_origin(root: &Node) -> Result<f64> {
    Ok(local(root, &ROW_CONTENT)?.0)
}

/// Ends the circuit name `LENGTH_GAP` before a length label at the row x `length_x`.
pub(super) fn circuit_box(root: &mut Node, length_x: f64) -> Result<()> {
    let origin = row_origin(root)?;
    let stacker = idf::expect(root, "track_text_stacker")?;
    let text_x = origin + idf::position(stacker).map_or(0.0, |p| p[0]);
    let gap = param_f(stacker, "gap")?;
    let name = param_f(idf::expect(root, "track_name_text")?, "boxWidth")?;
    let circuit = length_x - LENGTH_GAP - (text_x + name + gap);
    if circuit < 1.0 {
        return Err(err(format!(
            "{PILL}: only {circuit:.2} left for the circuit name"
        )));
    }
    let c = idf::find_mut(root, "circuit_name_text")
        .ok_or_else(|| err(format!("{PILL} has no circuit_name_text")))?;
    idf::set_param(c, "boxWidth", idf::fp32(circuit))
}

/// Sizes a row's length label: `width` wide in the length style.
pub(super) fn length_box(e: &mut Node, width: f64) -> Result<()> {
    idf::set_param(e, "boxWidth", idf::fp32(width))?;
    idf::set_param_like(e, "style", Val::str(LENGTH_STYLE))
}

/// TT_PILL from the Grand Prix row scene: the row's content moved left by the round column it drops, so the
/// flag starts at the row's edge, and the round label moved to the right end to show the circuit length. The
/// circuit name ends before it.
pub fn pill_scene(stock: &[u8]) -> Result<Vec<u8>> {
    idf::renamed_scene(stock, PILL, TT_PILL, |root| {
        let column = x_of(root, "track_flag")? - x_of(root, "round_stacker")?;
        if (column - ROW_SHIFT).abs() > 0.01 {
            return Err(err(format!(
                "{PILL}: the flag is {column:.2} right of the round column, not {ROW_SHIFT}"
            )));
        }
        let fade = x_of(root, "transition_fade_content")?;
        set_x(root, "transition_fade_content", fade - ROW_SHIFT)?;
        circuit_box(root, LENGTH_X)?;
        let origin = row_origin(root)?;
        set_x(root, "round_stacker", LENGTH_X - origin)?;
        let length =
            idf::find_mut(root, "round text").ok_or_else(|| err(format!("{PILL} has no round text")))?;
        length_box(length, LENGTH_WIDTH)
    })
}

/// TT_HEADER from the Grand Prix rows' header, its titles moved left with the rows.
pub fn header_scene(stock: &[u8]) -> Result<Vec<u8>> {
    idf::renamed_scene(stock, HEADER, TT_HEADER, |root| {
        let fade = x_of(root, "transition_fade_content")?;
        set_x(root, "transition_fade_content", fade - ROW_SHIFT)
    })
}

/// Points the reference `e` from the stock scene `from` at its copy `to`, keeping `from`'s material binding.
pub(super) fn repoint(e: &mut Node, from: &str, to: &str) -> Result<()> {
    idf::retarget(e, to)?;
    idf::set_param(e, "XrefMaterialBinding", Val::str(idf::material_binding(from)))
}

fn swap_refs(e: &mut Node, swaps: &[(&str, &str)], found: &mut BTreeSet<String>) -> Result<()> {
    let swap = idf::param_str(e, "fileRef").and_then(|f| swaps.iter().copied().find(|(a, _)| *a == f));
    if let Some((from, to)) = swap {
        repoint(e, from, to)?;
        found.insert(from.to_owned());
    }
    if e.as_obj()
        .and_then(|o| o.get("children"))
        .and_then(Node::as_arr)
        .is_some()
    {
        for c in idf::children_mut(e)? {
            swap_refs(c, swaps, found)?;
        }
    }
    Ok(())
}

/// The Grand Prix rows' stack renamed `to`, its references to the stock scenes in `swaps` pointed at their copies.
/// They keep the stock scenes' material bindings, clips and meshes, which they name by path.
pub(super) fn stack_scene(stock: &[u8], to: &str, swaps: &[(&str, &str)]) -> Result<Vec<u8>> {
    idf::renamed_scene(stock, STACK, to, |root| {
        let mut found = BTreeSet::new();
        swap_refs(root, swaps, &mut found)?;
        match swaps.iter().find(|(from, _)| !found.contains(*from)) {
            Some((from, _)) => Err(err(format!("{STACK} has no reference to {from}"))),
            None => Ok(()),
        }
    })
}

/// The three row scenes, built from the Grand Prix ones in `src`.
pub(super) fn row_scenes(src: &Path) -> Result<Vec<Added>> {
    Ok(vec![
        (
            TT_STACK.to_owned(),
            "UILayout",
            vec![stack_scene(
                &read_frag(src, STACK, 0)?,
                TT_STACK,
                &[(PILL, TT_PILL), (HEADER, TT_HEADER)],
            )?],
        ),
        (
            TT_PILL.to_owned(),
            "UILayout",
            vec![pill_scene(&read_frag(src, PILL, 0)?)?],
        ),
        (
            TT_HEADER.to_owned(),
            "UILayout",
            vec![header_scene(&read_frag(src, HEADER, 0)?)?],
        ),
    ])
}

/// The edited track_select.ui and track_select.idf of one archive, and the row scenes the idf points at.
pub(super) struct Edit {
    pub(super) ui: Vec<u8>,
    pub(super) scene: Vec<u8>,
    pub(super) rows: Vec<Added>,
}

impl Edit {
    pub(super) fn patches<'a>(self) -> Vec<(&'static str, usize, Patch<'a>)> {
        let Edit { ui, scene, .. } = self;
        vec![
            (UI, 0, Box::new(move |_: &[u8]| Ok(ui)) as Patch),
            (SCENE, 0, Box::new(move |_: &[u8]| Ok(scene)) as Patch),
        ]
    }
}

/// The track select edit of the archive `rel`, read from `input`; `None` when another addon's copy of the screen
/// already has the tabs, or (with a warning) can't take them.
pub(super) fn edit(
    input: &dyn Fn(&str) -> PathBuf,
    writer: &Writer,
    rel: &str,
    lines: &mut Vec<String>,
    warnings: &mut Vec<String>,
) -> Result<Option<Edit>> {
    let src = input(&ui_file(rel));
    let built = (|| -> Result<Option<Edit>> {
        let ui = read_frag(&src, UI, 0)?;
        let scene = read_frag(&src, SCENE, 0)?;
        if taken(&ui, &scene)? {
            return Ok(None);
        }
        let gp_src = input(&ui_file(GP_ARCHIVE));
        let gp = read_frag(&gp_src, GP_UI, GP_FRAGMENT)?;
        Ok(Some(Edit {
            ui: build_ui(&ui, &gp)?,
            scene: build_scene(&scene)?,
            rows: row_scenes(&gp_src)?,
        }))
    })();
    match built {
        Ok(Some(e)) => Ok(Some(e)),
        Ok(None) => {
            lines.push(format!(
                "ui: the track select in {rel} already has Base and Addon tabs; left as it is"
            ));
            Ok(None)
        }
        Err(e) => {
            let by = [(rel, UI), (rel, SCENE), (GP_ARCHIVE, GP_UI)]
                .into_iter()
                .find_map(|(erp, res)| writer(&ui_file(erp), res));
            let Some(addon) = by else { return Err(e) };
            warnings.push(format!(
                "ui: {addon} has its own copy of the track select in {rel}, which Swofty can't edit; it keeps the \
                 carousel there while it's on ({e})"
            ));
            Ok(None)
        }
    }
}

/// The resources `rel` and the shared archives hold.
pub(super) fn names_with_shared(input: &dyn Fn(&str) -> PathBuf, rel: &str) -> Result<BTreeSet<String>> {
    let mut have = BTreeSet::new();
    for shared in SHARED.iter().copied().chain([rel]) {
        let f = ErpFile::open(&input(&ui_file(shared)))?;
        have.extend(f.erp.resources.iter().map(|r| r.name.clone()));
    }
    Ok(have)
}

/// Checks the written archives `checked` in `out` against the game's UI loader rules; `what` names the edit that
/// broke them.
pub(super) fn loader_check(
    input: &dyn Fn(&str) -> PathBuf,
    out: &Path,
    checked: &[&str],
    what: &str,
) -> Result<()> {
    let files: Vec<(String, PathBuf, PathBuf)> = checked
        .iter()
        .map(|rel| (ui_file(rel), input(&ui_file(rel)), out.join(ui_file(rel))))
        .collect();
    let pairs: Vec<(&str, &Path, &Path)> = files
        .iter()
        .map(|(name, src, dst)| (name.as_str(), src.as_path(), dst.as_path()))
        .collect();
    let report = check::archive_files(&pairs)?;
    if report.hard.is_empty() {
        return Ok(());
    }
    let found: Vec<String> = report.hard.iter().map(ToString::to_string).collect();
    Err(Error::Other(format!(
        "{what} breaks the game's UI loader rules: {}",
        found.join("; ")
    )))
}

/// Writes screens/track_select.erp with the track select edit and the Grand Prix row scenes it uses, copied from
/// flow_frontend.erp, and checks both archives against the game's UI loader rules. The archives it wrote.
pub(super) fn write_screen(
    input: &dyn Fn(&str) -> PathBuf,
    writer: &Writer,
    out: &Path,
    frontend: bool,
    lines: &mut Vec<String>,
    warnings: &mut Vec<String>,
    archives: &ArchiveWriter,
) -> Result<Vec<&'static str>> {
    let rel = ARCHIVES[1];
    let mut written = Vec::new();
    if let Some(mut e) = edit(input, writer, rel, lines, warnings)? {
        let rows = std::mem::take(&mut e.rows);
        let src = input(&ui_file(rel));
        let have = names_with_shared(input, rel)?;
        let plan = hub::copy_plan(&ErpFile::open(&input(&ui_file(GP_ARCHIVE)))?, &have, &[STACK])?;
        lines.push(format!(
            "ui: the track select copies {} Grand Prix row resources from {GP_ARCHIVE} into {rel}",
            plan.add.len()
        ));
        write_archive_copying(
            &src,
            &out.join(ui_file(rel)),
            e.patches(),
            rows,
            plan.add,
            archives,
        )?;
        written.push(rel);
    }
    let checked: Vec<&str> = written
        .iter()
        .copied()
        .chain(frontend.then_some(ARCHIVES[0]))
        .collect();
    if checked.is_empty() {
        return Ok(written);
    }
    loader_check(input, out, &checked, "the track select list")?;
    lines.push(format!(
        "ui: the Time Trial track select is a Base / Addon list with the preview on the right in {} archive(s)",
        checked.len()
    ));
    Ok(written)
}
