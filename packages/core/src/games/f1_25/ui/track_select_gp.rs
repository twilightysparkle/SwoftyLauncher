//! The Grand Prix track select's rounds under BASE and ADDON tabs: every round's track toggle steps through the
//! tracks of one tab, the tab bar sits on LT/RT (LB/RB are the solo hub's tabs), and every row shows the circuit
//! name and length.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use swofty_formats::erp::ErpFile;
use swofty_formats::pkg::{Node, Pkg};

use super::archives::{Added, ArchiveWriter, read_frag, write_archive_copying};
use super::era::{first_root, set_dbentry, set_layout, template_mut};
use super::node::*;
use super::track_select::{self as tt, TAB_BAR};
use super::{Patch, Writer, check, hub, idf, share_setup, ui_file};
use crate::Result;

pub const ARCHIVES: [&str; 2] = ["flow_frontend.erp", "screens/solo_container.erp"];
pub const UI: &str = tt::GP_UI;
pub const FRAGMENT: usize = tt::GP_FRAGMENT;
pub const STOCK_SCENE: &str = "eaid://ui_package/art/screens/lobby/lobby_custom_track_select.idf";
pub const SCENE: &str = "eaid://ui_package/art/screens/lobby/swofty_gp_track_select.idf";
pub const STACK: &str =
    "eaid://ui_package/art/components/leaderboards/custom_track_select/swofty_gp_track_stack.idf";
pub const PILL: &str =
    "eaid://ui_package/art/components/leaderboards/custom_track_select/swofty_gp_track_pill.idf";
pub const TEMPLATE: &str = "solo_track_select";
pub const ROUND_LIST: &str = "selected_round.track_list";
pub const LENGTH: &str = "length";
/// A round's selected_track is the track record's node (record+0x2c0), not the track's contextual node
/// (Trk_TrackVm_FillFromGdbRow 0x142e3ff00) that a Time Trial row is and whose title, circuit and base_track it reads.
/// The round reaches that node as selected_track_contextual_data, where the stock row reads its title.
pub const CONTEXTUAL: &str = "selected_track_contextual_data.";
pub const EMPTY_TEXT: &str = "No addon tracks";

const ROUNDS: &str = "content.track_list.rounds_list";
const FLAGS: &str = "content.flags_list.list";
const HOLDER: [&str; 3] = [
    "transition_holder",
    "transition_holder_content_left_right",
    "transition_holder_tab",
];
const COMPONENTS: [&str; 2] = [
    "eaid://ui_package/art/components/customisation/primary_toggle_cstm_navigation.idf",
    "eaid://ui_package/art/components/general/gen_screen_instruction.idf",
];
const TABS_AT: (f64, f64) = (-3.45, 3.29);
const EMPTY_AT: (f64, f64) = (-6.4, 3.36);
const EMPTY_SCALE: f64 = 0.45;
const LENGTH_X: f64 = 6.3;
const LENGTH_WIDTH: f64 = 1.3;

fn template(doc: &mut Pkg) -> Result<&mut Node> {
    template_mut(doc.root.o_mut()?, TEMPLATE)
}

pub fn has_tabs(ui: &[u8]) -> Result<bool> {
    let mut doc = Pkg::parse(ui)?;
    Ok(template(&mut doc)?
        .slot(CHILDREN)?
        .iter()
        .any(|k| k.is_node() && k.name() == TAB_BAR))
}

fn row(entry: &mut Node) -> Result<()> {
    let at = format!("{TEMPLATE}.{ROUNDS}.{}.content", entry.name());
    let content = entry.child_mut("content")?;
    let mut length = content.child("round")?.clone();
    rename(&mut length, LENGTH)?;
    set_layout(&mut length, &[tt::LENGTH_TEXT])?;
    tt::length_label(&mut length, &format!("{CONTEXTUAL}{}", tt::LENGTH))?;
    set_prop(
        &mut length,
        "visible",
        prop(boolv(false), Some("valid_track_toggle")),
    )?;
    let kids = content.slot_mut(CHILDREN)?;
    let after = kids
        .iter()
        .position(|k| k.is_node() && k.name() == "circuit")
        .ok_or_else(|| err(format!("{at} has no circuit")))?;
    kids.insert(after + 1, length);
    let named = vec![sig(&format!("{at}.now_is_available"), "query", "no")];
    tt::circuit_label(content, &at, &format!("{CONTEXTUAL}{}", tt::CIRCUIT), named)
}

/// home_solo.ui's Grand Prix track select with each round's row showing the circuit name and length, the flag strip
/// over the selected round's toggle list, a BASE / ADDON tab bar on LT/RT (a copy of the Time Trial weather bar from
/// `tt_ui`, over `track_tabs`, shown once the core fills it) and an empty-tab line, on the scene SCENE. The rounds'
/// toggles keep their stock `track_list`, which the core points at each round's tab list.
pub fn build_ui(data: &[u8], tt_ui: &[u8]) -> Result<Vec<u8>> {
    let mut doc = Pkg::parse(data)?;
    if doc.to_bytes()? != data {
        return Err(err(format!("{UI} does not round-trip")));
    }
    if has_tabs(data)? {
        return Err(err(format!("{TEMPLATE} already has {TAB_BAR}")));
    }
    let weather_bar = first_screen_of(tt_ui)?;
    if weather_bar.name() != tt::SCREEN {
        return Err(err(format!(
            "{}: the first screen is {}, not {}",
            tt::UI,
            weather_bar.name(),
            tt::SCREEN
        )));
    }
    let tpl = template(&mut doc)?;
    let rounds_at = format!("{TEMPLATE}.{ROUNDS}");
    for entry in tpl.find_mut(ROUNDS)?.slot_mut(CHILDREN)? {
        if entry.is_node() && entry.type_code() == "UILE" {
            row(entry)?;
            fix_ids(entry, Some(&rounds_at));
        }
    }
    let flags = tpl.find_mut(FLAGS)?;
    for key in ["data", "dataContext"] {
        set_dbentry(flags, key, ROUND_LIST)?;
    }
    let bar_at = format!("{TEMPLATE}.{TAB_BAR}");
    let selector_at = format!("{bar_at}.weather_selector");
    let mut bar = tt::tab_bar(weather_bar.child("weather")?, TEMPLATE)?;
    set_prop(&mut bar, "visible", prop(boolv(false), Some(tt::READY)))?;
    let selector = bar.child_mut("weather_selector")?;
    tt::trigger_prompts(selector)?;
    set_bool(selector.child_mut("pages")?, "handleInput", false)?;
    let mut keys = tt::trigger_keys(
        tpl.child("back_listener")?,
        TEMPLATE,
        "track_tab",
        &format!("{selector_at}.pages"),
        &format!("{selector_at}.audio_trigger"),
    )?;
    for k in &mut keys {
        set_prop(k, "enabled", prop(boolv(false), Some(tt::READY)))?;
    }
    let empty = tt::empty_state(weather_bar.child("screen_instruction")?, TEMPLATE, EMPTY_TEXT)?;
    wire_command(tpl, "setup_ui_nodes", &bar_at, "trigger")?;
    hub::on_scene(tpl, SCENE)?;
    let kids = tpl.slot_mut(CHILDREN)?;
    kids.push(bar);
    kids.extend(keys);
    kids.push(empty);
    let mut have = Vec::new();
    node_paths_of(tpl, "", &mut have);
    let have: BTreeSet<String> = have.into_iter().map(|(p, _)| p).collect();
    tt::prune(tpl.child_mut(TAB_BAR)?, TEMPLATE, &have)?;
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

/// SCENE from the Grand Prix screen's scene: the rounds' stack pointed at STACK, and the Time Trial scene's tab bar
/// and instruction line (from `tt_scene`) copied into the rounds panel's header row, right of ROUND and TRACK: the
/// tab bar at its right end and the empty-tab line, scaled to the header's text, between. The row above the panel is
/// the Solo hub's own tab bar.
pub fn build_scene(stock: &[u8], tt_scene: &[u8]) -> Result<Vec<u8>> {
    let tt_doc = Pkg::parse(tt_scene)?;
    let src = first_root(&tt_doc)?;
    let nav = idf::detached(idf::expect(src, "tab_navigation")?);
    let mut line = idf::detached(idf::expect(src, "screen_instruction")?);
    tt::scale_to(&mut line, EMPTY_SCALE)?;
    idf::renamed_scene(stock, STOCK_SCENE, SCENE, |root| {
        let stack = idf::find_mut(root, "custom_track_select_stack")
            .ok_or_else(|| err(format!("{STOCK_SCENE} has no custom_track_select_stack")))?;
        tt::repoint(stack, tt::STACK, STACK)?;
        tt::place(root, &HOLDER, nav, tt::TAB_SCENE, TABS_AT)?;
        tt::place(root, &HOLDER, line, tt::EMPTY_SCENE, EMPTY_AT)
    })
}

/// PILL from the Grand Prix row scene: a copy of the round label at the row's right end, before the toggle arrows,
/// for the circuit length, and the circuit name ending before it.
pub fn pill_scene(stock: &[u8]) -> Result<Vec<u8>> {
    idf::renamed_scene(stock, tt::PILL, PILL, |root| {
        let column = idf::position(idf::expect(root, "round_stacker")?)
            .ok_or_else(|| err(format!("{} has no round_stacker position", tt::PILL)))?;
        let label = idf::expect(root, "round text")?;
        let y = idf::position(label).map_or(0.0, |p| p[1]);
        let mut length = idf::detached(label);
        tt::length_box(&mut length, LENGTH_WIDTH)?;
        length
            .o_mut()?
            .set("position", Node::Val(idf::vec3([0.0, 0.0, column[2], 0.0])));
        let (_, content_y) = tt::local(root, &tt::ROW_CONTENT)?;
        tt::place(
            root,
            &tt::ROW_CONTENT,
            length,
            tt::LENGTH_TEXT,
            (LENGTH_X, content_y + column[1] + y),
        )?;
        tt::circuit_box(root, LENGTH_X)
    })
}

/// SCENE, STACK and PILL, built from the Grand Prix scenes in `src` and the Time Trial scene in `tt_src`.
pub(super) fn scenes(src: &Path, tt_src: &Path) -> Result<Vec<Added>> {
    Ok(vec![
        (
            SCENE.to_owned(),
            "UILayout",
            vec![build_scene(
                &read_frag(src, STOCK_SCENE, 0)?,
                &read_frag(tt_src, tt::SCENE, 0)?,
            )?],
        ),
        (
            STACK.to_owned(),
            "UILayout",
            vec![tt::stack_scene(
                &read_frag(src, tt::STACK, 0)?,
                STACK,
                &[(tt::PILL, PILL)],
            )?],
        ),
        (
            PILL.to_owned(),
            "UILayout",
            vec![pill_scene(&read_frag(src, tt::PILL, 0)?)?],
        ),
    ])
}

/// The edited home_solo.ui of one archive and the scenes it uses.
pub(super) struct Edit {
    pub(super) ui: Vec<u8>,
    pub(super) added: Vec<Added>,
}

impl Edit {
    pub(super) fn patch<'a>(ui: Vec<u8>) -> (&'static str, usize, Patch<'a>) {
        (UI, FRAGMENT, Box::new(move |_: &[u8]| Ok(ui)) as Patch)
    }
}

/// The Grand Prix track select edit of the archive `rel`, read from `input`; `None` when another addon's copy of the
/// screen already has the tabs, or (with a warning) can't take them.
pub(super) fn edit(
    input: &dyn Fn(&str) -> PathBuf,
    writer: &Writer,
    rel: &str,
    lines: &mut Vec<String>,
    warnings: &mut Vec<String>,
) -> Result<Option<Edit>> {
    let src = input(&ui_file(rel));
    let tt_src = input(&ui_file(tt::ARCHIVES[0]));
    let built = (|| -> Result<Option<Edit>> {
        let ui = read_frag(&src, UI, FRAGMENT)?;
        if has_tabs(&ui)? {
            if !share_setup::has_row(&ui)? {
                warnings.push(share_setup::left_out(writer, rel, "it already has other tabs"));
            }
            return Ok(None);
        }
        let tt_ui = read_frag(&tt_src, tt::UI, 0)?;
        Ok(Some(Edit {
            ui: build_ui(&ui, &tt_ui)?,
            added: scenes(&src, &tt_src)?,
        }))
    })();
    match built {
        Ok(Some(mut e)) => {
            share_setup::add(input, writer, rel, &mut e, warnings);
            Ok(Some(e))
        }
        Ok(None) => {
            lines.push(format!(
                "ui: the Grand Prix track select in {rel} already has Base and Addon tabs; left as it is"
            ));
            Ok(None)
        }
        Err(e) => {
            let by = [
                (rel, UI),
                (rel, STOCK_SCENE),
                (tt::ARCHIVES[0], tt::UI),
                (tt::ARCHIVES[0], tt::SCENE),
            ]
            .into_iter()
            .find_map(|(erp, res)| writer(&ui_file(erp), res));
            let Some(addon) = by else { return Err(e) };
            warnings.push(format!(
                "ui: {addon} has its own copy of the Grand Prix track select in {rel}, which Swofty can't edit; it \
                 keeps every track on one list there, and the Time Trial team select has no Share Car Setup row, \
                 while it's on ({e})"
            ));
            Ok(None)
        }
    }
}

/// Writes screens/solo_container.erp with the Grand Prix track select edit, copying in from flow_frontend.erp any
/// part of the tab bar's components it lacks, and checks it and (when `frontend`, flow_frontend.erp got the edit too)
/// flow_frontend.erp against the game's UI loader rules. The archives it wrote.
pub(super) fn write_container(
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
    if let Some(Edit { ui, added }) = edit(input, writer, rel, lines, warnings)? {
        let src = input(&ui_file(rel));
        let have = tt::names_with_shared(input, rel)?;
        let plan = hub::copy_plan(&ErpFile::open(&input(&ui_file(ARCHIVES[0])))?, &have, &COMPONENTS)?;
        if !plan.add.is_empty() {
            lines.push(format!(
                "ui: the Grand Prix track select copies {} tab bar resources from {} into {rel}",
                plan.add.len(),
                ARCHIVES[0]
            ));
        }
        write_archive_copying(
            &src,
            &out.join(ui_file(rel)),
            vec![Edit::patch(ui)],
            added,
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
    tt::loader_check(input, out, &checked, "the Grand Prix track select tabs")?;
    lines.push(format!(
        "ui: the Grand Prix track select steps each round through its Base or Addon tracks in {} archive(s)",
        checked.len()
    ));
    Ok(written)
}
