//! An entry's rows page: its panel, its rows scrolled in view, its title and the view model it binds to.

use swofty_formats::pkg::{Node, Val};

use super::page_rows::{Row, RowKind, number, state_value};
use super::text::{clip_lines, fit, tagged, wrap_text};
use super::{ADJUST_TOOLTIP, Entry, LIGHT_TAG, PAGE_LAYOUT, STATE, Sources, TAG_STYLE, VISIBLE_ROWS};
use crate::Result;
use crate::manifest::OptionType;
use crate::ui::node::*;

pub(in crate::games::f1_25::ui) fn as_group(n: &mut Node) -> Result<()> {
    let keep = [
        "id", "version", "type", "nameId", "name", "animData", "enabled", "visible",
    ];
    let p = n.props_mut()?;
    p.items
        .retain(|(k, _)| k.as_str().is_some_and(|k| keep.contains(&k)));
    p.at_mut("type")?.v_mut()?.set_u32(fourcc("UIGP"));
    n.a_mut()?[BEHAVIOURS] = behaviours(GROUP_BEHAVIOURS);
    Ok(())
}

pub(super) fn adjust_tip(fr: &mut Frame, keep_select: bool) -> Result<()> {
    let old = fr.tooltips_old.clone();
    let tips = fr.tooltips.slot_mut(CHILDREN)?;
    let mut c = tips
        .iter()
        .find(|c| c.name() == "select")
        .cloned()
        .ok_or_else(|| err("the tooltips have no select"))?;
    rename_refs(&mut c, &format!("{old}.select"), &format!("{old}.adjust"));
    rename(&mut c, "adjust")?;
    set_prop_value(&mut c, "tooltipsName", Val::str(ADJUST_TOOLTIP))?;
    if !keep_select {
        tips.retain(|x| x.name() != "select");
    }
    tips.push(c);
    Ok(())
}

fn about_text(e: &Entry) -> String {
    fit([e.details(), e.description.to_owned()]
        .into_iter()
        .filter(|x| !x.is_empty())
        .collect::<Vec<_>>()
        .join("\n"))
}

pub(super) fn panel(
    src: &Sources,
    sname: &str,
    e: &Entry,
    first_title: &str,
    first_body: &str,
) -> Result<[Node; 2]> {
    let body = about_text(e);
    let upper = fit(e.upper());
    let mut cat = instance(
        src.t("settings_edit_description_category")?,
        sname,
        "about",
        &[("title", &upper), ("body", &body)],
        true,
    )?;
    for c in cat.slot_mut(CHILDREN)? {
        if c.name() == "icon" {
            set_bool(c, "visible", false)?;
        }
    }
    let mut panel = instance(
        src.t("settings_edit_description_panel")?,
        sname,
        "description",
        &[],
        true,
    )?;
    let set = instance(
        src.t("settings_edit_description_set")?,
        &format!("{sname}.description"),
        "set",
        &[("title", first_title), ("body", first_body)],
        true,
    )?;
    panel.slot_mut(CHILDREN)?.push(set);
    Ok([cat, panel])
}

pub(super) fn build_page(src: &Sources, e: &Entry, rows: &[Row], adjustable: bool) -> Result<Node> {
    let sname = e.screen.as_str();
    let scr = src.screen(sname, PAGE_LAYOUT)?;
    let mut fr = src.frame(sname)?;
    if adjustable {
        adjust_tip(&mut fr, rows.iter().any(|r| matches!(r.kind, RowKind::Button(_))))?;
    } else {
        fr.tooltips.slot_mut(CHILDREN)?.retain(|x| x.name() != "select");
    }
    let mut kids = vec![
        src.title(sname, "settings_edit_screen", &fit(e.upper()))?,
        hidden("hide_filter", &["filter"]),
        hidden("hide_scroll_bar", &["scroll_bar"]),
    ];
    let first = rows.first().ok_or_else(|| err(format!("{sname} has no rows")))?;
    kids.extend(panel(src, sname, e, &first.title, &first.body)?);
    let start = kids.len();
    let mut rows_at = Vec::new();
    let has_previews = !e.all.is_empty() && e.options.iter().any(|o| o.o.graph.is_some());
    for r in rows {
        let key = r.key.as_str();
        if let Some(section) = r.section {
            // The stock header is a group with a label. Leave it out of the focus chain and view model.
            kids.push(instance(
                src.t("settings_edit_group_header")?,
                sname,
                &format!("section_{key}"),
                &[("label", &fit(section.to_owned()))],
                false,
            )?);
        }
        let mut t = match &r.kind {
            RowKind::Button(opt) if opt.o.kind == OptionType::Action => command_button(
                src,
                sname,
                key,
                &format!("o{}", opt.local),
                &format!("swofty_action:{}", opt.local),
            )?,
            RowKind::Button(opt) => {
                let mut control = command_button(
                    src,
                    sname,
                    key,
                    &format!("o{}", opt.local),
                    &format!("swofty_bind:{}", opt.local),
                )?;
                for (event_name, direction) in [("navLeft", "prev"), ("navRight", "next")] {
                    let cmd = format!("swofty_bind_{direction}:{}", opt.local);
                    add_events(
                        &mut control,
                        vec![event(event_name, vec![raise_cmd(sname, event_name, &cmd, &cmd)])],
                    )?;
                }
                control
            }
            RowKind::Info(value) => {
                let mut t = instance(
                    src.t("settings_edit_toggle")?,
                    sname,
                    key,
                    &[("toggle.label", &r.label), ("toggle.value", &fit(value.clone()))],
                    true,
                )?;
                let tg = t.child_mut("toggle")?;
                as_group(tg)?;
                for c in tg.slot_mut(CHILDREN)? {
                    if matches!(c.name(), "indicator" | "left_arrow" | "right_arrow") {
                        set_bool(c, "visible", false)?;
                    }
                }
                t
            }
            RowKind::Slider(opt) => {
                let o = opt.o;
                let cur = state_value(o)?;
                let mut t = instance(
                    src.t("settings_edit_slider")?,
                    sname,
                    key,
                    &[
                        ("slider.label", &r.label),
                        ("slider.value", &fit(cur.text.clone())),
                    ],
                    true,
                )?;
                let vals = o
                    .states
                    .iter()
                    .map(|s| number(&s.value))
                    .collect::<Result<Vec<_>>>()?;
                let sl = t.child_mut("slider")?;
                let p = sl.props_mut()?;
                p.drop_key("dataContext");
                p.set(
                    "value",
                    prop(f32v(number(&cur.value)?), Some(&format!("{STATE}.s{}", opt.k))),
                );
                p.set("min", prop(f32v(vals[0]), None));
                p.set(
                    "max",
                    prop(
                        f32v(
                            *vals
                                .last()
                                .ok_or_else(|| err(format!("option {} has no states", o.id)))?,
                        ),
                        None,
                    ),
                );
                p.set("step", prop(f32v(1.0), None));
                let c = o.current;
                set_bool(sl.child_mut("left_toggle")?, "enabled", c > 0)?;
                set_bool(sl.child_mut("right_toggle")?, "enabled", c + 1 < vals.len())?;
                set_bool(sl.child_mut("indicator")?, "visible", false)?;
                t
            }
            RowKind::Toggle(opt) => {
                let o = opt.o;
                let c = o.current;
                let cur = state_value(o)?;
                let mut t = instance(
                    src.t("settings_edit_toggle")?,
                    sname,
                    key,
                    &[
                        ("toggle.label", &r.label),
                        ("toggle.value", &fit(cur.text.clone())),
                    ],
                    true,
                )?;
                let tg = t.child_mut("toggle")?;
                as_group(tg)?;
                set_bool(tg.child_mut("indicator")?, "visible", false)?;
                set_bool(tg.child_mut("left_arrow")?, "enabled", c > 0)?;
                set_bool(tg.child_mut("right_arrow")?, "enabled", c + 1 < o.states.len())?;
                t
            }
        };
        // Keep the stock description above the preview. Restore the full addon summary on other rows.
        let preview = has_previews
            && match &r.kind {
                RowKind::Slider(opt) | RowKind::Toggle(opt) | RowKind::Button(opt) => opt.o.graph.is_some(),
                _ => false,
            };
        let body = if preview {
            fit(clip_lines(&wrap_text(&r.body, 40), 5, 40))
        } else {
            r.body.clone()
        };
        let mut focused = vec![
            sig_with(
                &format!("{sname}.description.set.title"),
                "setText",
                "focused",
                &[("text", r.title.as_str().into())],
            ),
            sig_with(
                &format!("{sname}.description.set.body"),
                "setText",
                "focused",
                &[("text", body.as_str().into())],
            ),
        ];
        if has_previews {
            let about = if preview {
                fit(clip_lines(&wrap_text(&e.details(), 40), 1, 40))
            } else {
                about_text(e)
            };
            focused.push(sig_with(
                &format!("{sname}.about.body"),
                "setText",
                "focused",
                &[("text", about.as_str().into())],
            ));
        }
        let mut evs = vec![event("focused", focused)];
        if let RowKind::Slider(opt) | RowKind::Toggle(opt) = &r.kind {
            let k = opt.k;
            evs.push(event(
                "navRight",
                vec![sig(&format!("{sname}.o{k}_next"), "query", "navRight")],
            ));
            evs.push(event(
                "navLeft",
                vec![sig(&format!("{sname}.o{k}_prev"), "query", "navLeft")],
            ));
        }
        add_events(&mut t, evs)?;
        rows_at.push(kids.len());
        kids.push(t);
    }
    // Custom career and standalone pages have a separate option list and no full manifest.
    if !e.all.is_empty() && super::dynamic::needed(rows) {
        super::dynamic::bind(sname, rows, &rows_at, &mut kids, &mut fr)?;
    } else {
        chain_focus(sname, &mut kids, &rows_at)?;
        fr.before_focus = scroll_rows(sname, &mut kids, start, &rows_at)?;
    }
    let first = kids[rows_at[0]].name().to_owned();
    finish(scr, fr, kids, &first)
}

/// The stacker counts every child from `start`, including headings. Only the rows
/// in `rows_at` can take focus, so a single step can scroll more than one child.
pub(super) fn scroll_rows(
    sname: &str,
    kids: &mut [Node],
    start: usize,
    rows_at: &[usize],
) -> Result<Vec<Node>> {
    if kids.len() - start <= VISIBLE_ROWS {
        return Ok(Vec::new());
    }
    let paths: Vec<String> = kids[start..]
        .iter()
        .map(|k| format!("{sname}.{}", k.name()))
        .collect();
    let mut top = 0;
    for pair in rows_at.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let hidden = |row: usize| (row + 1 - start).saturating_sub(VISIBLE_ROWS);
        let hide = &paths[hidden(a)..hidden(b)];
        if !hide.is_empty() {
            add_events(
                &mut kids[a],
                vec![event(
                    "navDown",
                    hide.iter().map(|p| sig(p, "hide", "navDown")).collect(),
                )],
            )?;
        }
        // Bring the previous setting and its heading back together.
        let show = &paths[top..=a - start];
        add_events(
            &mut kids[b],
            vec![event(
                "navUp",
                show.iter().map(|p| sig(p, "show", "navUp")).collect(),
            )],
        )?;
        top = a + 1 - start;
    }
    // The game keeps hidden rows across visits. Restore them before the frame focuses row zero.
    Ok(super::home::scroll_to(&paths, 0, VISIBLE_ROWS, "opened_screen"))
}

pub(super) fn retitle(scr: &mut Node, e: &Entry) -> Result<()> {
    let upper = e.upper();
    let tag = e.kind.tag();
    set_text_value(
        scr.child_mut("screen_title")?.child_mut("title")?,
        &tagged(&upper, tag, LIGHT_TAG),
    )?;
    set_text_value(
        scr.child_mut("about")?.child_mut("title")?,
        &tagged(&upper, tag, TAG_STYLE),
    )
}

pub(super) fn command_button(
    src: &Sources,
    screen: &str,
    key: &str,
    binding: &str,
    command: &str,
) -> Result<Node> {
    let mut button = instance(
        src.t("settings_edit_button_text")?,
        screen,
        key,
        &[("label", ""), ("value", "")],
        false,
    )?;
    button
        .slot_mut(CHILDREN)?
        .retain(|c| !matches!(c.name(), "button_pressed" | "reset"));
    set_bool(button.child_mut("indicator")?, "visible", false)?;
    set_bool(button.child_mut("button_icon")?, "visible", false)?;
    bind_label(button.child_mut("label")?, &format!("{binding}.label"))?;
    bind_label(button.child_mut("value")?, &format!("{binding}.text"))?;
    add_events(
        &mut button,
        vec![event(
            "pressed",
            vec![
                sig(&format!("{screen}.audio_theme_trigger"), "confirm", "pressed"),
                raise_cmd(screen, "pressed", command, command),
            ],
        )],
    )?;
    Ok(button)
}

pub(super) fn bind_label(n: &mut Node, path: &str) -> Result<()> {
    let p = n.props_mut()?;
    p.set("text", obj(vec![("value", s("")), ("dbentry", s(path))]));
    p.set("localise", prop(boolv(false), None));
    Ok(())
}

pub(super) fn vm_page_bind(scr: &mut Node) -> Result<()> {
    set_prop(scr, "allowVMBinding", prop(boolv(true), None))
}

pub(super) fn vm_page(scr: &mut Node, e: &Entry) -> Result<()> {
    let sname = scr.name().to_owned();
    set_prop(scr, "allowVMBinding", prop(boolv(true), None))?;
    for opt in &e.options {
        let o = opt.o;
        if o.kind.is_button() {
            continue;
        }
        let row = scr.child_mut(&format!("row_{}", opt.k))?;
        let loc = format!("o{}", opt.local);
        let cmd = format!("{}:{}", e.id, o.id);
        let slider = o.kind == OptionType::Slider;
        let sound = if slider { "slider" } else { "toggle" };
        let (ctl, arrows) = if slider {
            let ctl = row.child_mut("slider")?;
            let p = ctl.props_mut()?;
            p.set("dataContext", obj(vec![("value", s("")), ("dbentry", s(&loc))]));
            p.set("value", prop(i32v(0), Some(&format!("{loc}.value"))));
            p.set("min", prop(i32v(0), Some(&format!("{loc}.min"))));
            p.set("max", prop(i32v(1), Some(&format!("{loc}.max"))));
            p.set("step", prop(i32v(1), None));
            (ctl, ["left_toggle", "right_toggle"])
        } else {
            (row.child_mut("toggle")?, ["left_arrow", "right_arrow"])
        };
        let (label, text) = if slider {
            ("label".to_owned(), "text".to_owned())
        } else {
            (format!("{loc}.label"), format!("{loc}.text"))
        };
        bind_label(ctl.child_mut("label")?, &label)?;
        bind_label(ctl.child_mut("value")?, &text)?;
        for a in arrows {
            set_bool(ctl.child_mut(a)?, "enabled", true)?;
        }
        for ev in scr.child_mut(&format!("row_{}", opt.k))?.slot_mut(EVENTS)? {
            let o = ev.o_mut()?;
            let nm = o.str_at("eventName")?.to_owned();
            let verb = match nm.as_str() {
                "navRight" => "next",
                "navLeft" => "prev",
                _ => continue,
            };
            let c = format!("swofty_{verb}:{cmd}");
            *o.at_mut("signals")?.a_mut()? = vec![
                sig(&format!("{sname}.audio_theme_trigger"), sound, &nm),
                raise_cmd(&sname, &nm, &c, &c),
            ];
        }
    }
    fix_ids(scr, None);
    Ok(())
}
