//! The Addons page: install cards, filters, the list in load order and the
//! selected addon's details and conflicts.

mod bar;
mod bulk;
mod conflicts;
mod detail;
mod drag;
mod filters;
mod folders;
mod keybinds;
mod list;
mod model;
mod needs;
mod options;
mod page;
mod panel;
pub(crate) mod panel_fit;
mod problems;
mod row;
mod select;
mod sync;
mod tools;
pub(crate) use tools::view_width;
mod workspace;

use std::time::Duration;

pub(crate) use model::AddonsPage;
pub(crate) use workspace::FOOT_HEIGHT;

const FADE: Duration = Duration::from_secs(4);
pub(crate) const DETAIL_W: f32 = 440.;
pub(crate) const SPLIT_AT: f32 = 1000.;
const ITEMS_SHOWN: usize = 10;
