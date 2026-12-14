mod actions;
mod career;
mod career_dialog;
mod career_edits;
mod career_set;
mod coop;
mod fix;
mod manager;
mod manager_born;
mod manager_page;
mod manager_preview;
mod manager_shown;
#[cfg(test)]
mod manager_tests;
mod model;
mod page;
mod preview;
mod room;
mod room_career;
mod room_dialog;
mod room_game;
mod room_steps;
mod rooms;
mod state;
mod steward;
#[cfg(test)]
mod tests;
mod tracker;
#[cfg(test)]
mod tracker_tests;

pub(crate) use career_set::kind_name;
pub(crate) use manager::{ManagerRooms, before_start, session_over};
pub(crate) use state::{Multiplayer, RoomLaunch};
pub(crate) use tracker::PlayWord;
