//! Pages with conditional options use the same F1 widgets as a static page.
//! The view model owns the viewport, while F1 still handles focus, hit tests,
//! descriptions, input prompts and scrolling the visible children into place.

use std::collections::BTreeMap;

use swofty_formats::pkg::Node;

use super::page_rows::{Row, RowKind, addon_rows};
use super::{Entry, Kind, VISIBLE_ROWS, entries, session_entries};
use crate::Result;
use crate::addons::settings::{SessionAddon, SessionMap, SessionOptionPages, SessionPageRow};
use crate::ui::node::*;

pub(super) fn needed(rows: &[Row]) -> bool {
    rows.iter().any(|r| match &r.kind {
        RowKind::Slider(opt) | RowKind::Toggle(opt) => {
            opt.o.graph.is_some() || !opt.o.visible_when.is_empty()
        }
        RowKind::Info(_) => false,
        RowKind::Button(_) => true,
    })
}

fn layout(e: &Entry) -> Vec<SessionPageRow> {
    let rows = addon_rows(e);
    if !needed(&rows) {
        return vec![];
    }
    rows.iter()
        .map(|r| SessionPageRow {
            option: match &r.kind {
                RowKind::Slider(opt) | RowKind::Toggle(opt) | RowKind::Button(opt) => Some(opt.local),
                RowKind::Info(_) => None,
            },
            heading: r.section.is_some(),
        })
        .collect()
}

/// Keep all indices in settings.json stable even when the pause page omits
/// options or a track package puts informational rows before the first setting.
pub fn link_option_pages(addons: &mut [SessionAddon], maps: &[SessionMap]) {
    if !addons.iter().any(|a| {
        a.options
            .iter()
            .any(|o| o.graph.is_some() || !o.visible_when.is_empty() || o.kind.is_button())
    }) {
        return;
    }
    let home = entries(addons, maps, &[]);
    let pause = session_entries(&home);
    let mut pages = BTreeMap::new();
    for e in home.iter().filter(|e| e.kind == Kind::Addon) {
        let rows = layout(e);
        if !rows.is_empty() {
            pages.insert(
                e.id.to_owned(),
                SessionOptionPages {
                    capacity: VISIBLE_ROWS,
                    home: rows,
                    pause: pause
                        .iter()
                        .find(|p| p.id == e.id)
                        .map(layout)
                        .unwrap_or_default(),
                },
            );
        }
    }
    for addon in addons {
        addon.option_pages = pages.remove(&addon.id);
    }
}

pub(super) fn bind(
    screen: &str,
    rows: &[Row],
    indices: &[usize],
    kids: &mut Vec<Node>,
    frame: &mut Frame,
) -> Result<()> {
    let mut targets = Vec::new();
    let buttons = rows.iter().any(|r| matches!(r.kind, RowKind::Button(_)));
    for (i, (row, &at)) in rows.iter().zip(indices).enumerate() {
        let path = format!("{screen}.{}", row.key);
        let key = format!("r{i}");
        let shown = bool_prop(false, Some(&format!("row{i}")), false);
        set_prop(&mut kids[at], "visible", shown.clone())?;
        set_prop(&mut kids[at], "enabled", shown)?;
        if row.section.is_some() {
            set_prop(
                &mut kids[at - 1],
                "visible",
                bool_prop(false, Some(&format!("heading{i}")), false),
            )?;
        }
        let commands = [("focused", "focus"), ("navUp", "up"), ("navDown", "down")];
        add_events(
            &mut kids[at],
            commands
                .map(|(name, action)| {
                    let cmd = format!("swofty_row_{action}:{i}");
                    event(name, vec![raise_cmd(screen, name, &cmd, &cmd)])
                })
                .into(),
        )?;
        let button = matches!(row.kind, RowKind::Button(_));
        let mut focus = vec![
            sig(&format!("{screen}.watchdog"), "stop", &key),
            sig(
                &format!("{screen}.tooltips.adjust"),
                if button { "hide" } else { "show" },
                &key,
            ),
        ];
        if buttons {
            focus.push(sig(
                &format!("{screen}.tooltips.select"),
                if button { "show" } else { "hide" },
                &key,
            ));
        }
        focus.push(sig(&path, "focus", &key));
        targets.push(event(&key, focus));
    }
    // No focusable rows. Keep the stock Back listener and clear the previous description.
    let mut empty = vec![
        sig(&format!("{screen}.watchdog"), "stop", "none"),
        sig(&format!("{screen}.tooltips.adjust"), "hide", "none"),
        sig_with(
            &format!("{screen}.description.set.title"),
            "setText",
            "none",
            &[("text", "".into())],
        ),
        sig_with(
            &format!("{screen}.description.set.body"),
            "setText",
            "none",
            &[("text", "".into())],
        ),
    ];
    if buttons {
        empty.push(sig(&format!("{screen}.tooltips.select"), "hide", "none"));
    }
    targets.push(event("none", empty));
    // The screen owns the view-model binding. Its MVCD child only reads the cursor.
    kids.push(mvcd_node(
        "row_focus",
        &format!("#view_model_data.{screen}.cursor"),
        targets,
    ));
    frame.focus_query = Some("row_focus");
    // Paused F1 screens dispatch UI commands but don't reliably tick the view model.
    // Keep plugin changes and capture results on the UI thread, even with no input.
    let timer = format!("{screen}.settings_refresh");
    let reset = |from: &str| sig_with(&timer, "reset", from, &[("duration", Attr::F32(0.05))]);
    frame.before_focus.push(reset("opened_screen"));
    frame.before_leave.push(sig(&timer, "stop", "finishedTranOut"));
    let expired = "time_out_expired";
    kids.push(node(
        "settings_refresh",
        "TIME",
        vec![],
        vec![event(
            expired,
            vec![
                raise_cmd(screen, expired, "swofty_settings_poll", ""),
                reset(expired),
            ],
        )],
        &[],
        &[],
    ));
    Ok(())
}
