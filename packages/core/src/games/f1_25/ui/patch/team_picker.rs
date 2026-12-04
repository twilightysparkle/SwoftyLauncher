//! The My Team team picker's routes: the wizard's team icons step opens the Driver Career team select, the team
//! select's Back returns to the team icons step, and the team and teammate selects go on to the wizard's next step
//! (classic drivers or confirm). The links are inert until the core's team picker (my_team::pick_team) fires the
//! first one and renames the team select's `open_team_mate_select` and `open_confirm_selections` to the wizard's next
//! step while it runs, so the teammate select is not opened from the picker.

use swofty_formats::pkg::Node;

use super::routes::{id_of, subpage_route};
use super::setup::{Placed, add_route};
use crate::Result;
use crate::ui::node::*;

pub const TEAM_ICONS: &str = "career_wizard_team_icons_select";
pub const TEAM_SELECT: &str = "driver_career_team_select";
pub const TEAM_MATE_SELECT: &str = "driver_career_team_mate_select";
pub const NEXT_STEPS: [&str; 2] = ["career_wizard_classic_drivers", "career_wizard_confirm"];

fn group<'a>(gs: &'a mut [Node], id: &str) -> Option<&'a mut Node> {
    gs.iter_mut().find(|g| id_of(g) == Some(id))
}

fn free_back(g: &Node) -> Result<String> {
    let taken: Vec<u32> = g
        .o()?
        .at("Routes")?
        .a()?
        .iter()
        .filter_map(|r| id_of(r)?.strip_prefix("back_")?.parse().ok())
        .collect();
    Ok(format!("back_{}", taken.iter().max().map_or(1, |n| n + 1)))
}

fn place(g: &mut Node, r: Node, placed: &mut Placed) -> Result<()> {
    let id = format!(
        "{}.{}",
        id_of(g).unwrap_or_default(),
        id_of(&r).unwrap_or_default()
    );
    add_route(g, r)?;
    placed.picker.push(id);
    Ok(())
}

/// routes_career_wizard.uir: the team icons step's link to the team select.
pub fn team_picker_wizard_routes(data: &[u8], placed: &mut Placed) -> Result<Vec<u8>> {
    edit(data, |p| {
        let gs = root_obj(p)?.at_mut("RouteGroupings")?.a_mut()?;
        if let Some(g) = group(gs, TEAM_ICONS) {
            place(g, subpage_route(TEAM_SELECT, TEAM_ICONS, TEAM_SELECT, 1), placed)?;
            placed.screens.push(TEAM_SELECT.to_owned());
        }
        Ok(())
    })
}

/// routes_career_customisation.uir: the team select's Back to the team icons step, and the team and teammate
/// selects' links to the wizard's next steps.
pub fn team_picker_select_routes(data: &[u8], placed: &mut Placed) -> Result<Vec<u8>> {
    edit(data, |p| {
        let gs = root_obj(p)?.at_mut("RouteGroupings")?.a_mut()?;
        if let Some(g) = group(gs, TEAM_SELECT) {
            let back = free_back(g)?;
            place(g, subpage_route(&back, TEAM_SELECT, TEAM_ICONS, 2), placed)?;
            for next in NEXT_STEPS {
                place(g, subpage_route(next, TEAM_SELECT, next, 1), placed)?;
            }
            placed.screens.push(TEAM_SELECT.to_owned());
        }
        if let Some(g) = group(gs, TEAM_MATE_SELECT) {
            for next in NEXT_STEPS {
                place(g, subpage_route(next, TEAM_MATE_SELECT, next, 1), placed)?;
            }
            placed.screens.push(TEAM_MATE_SELECT.to_owned());
        }
        placed.screens.push(TEAM_ICONS.to_owned());
        placed.screens.extend(NEXT_STEPS.iter().map(|s| (*s).to_owned()));
        Ok(())
    })
}
