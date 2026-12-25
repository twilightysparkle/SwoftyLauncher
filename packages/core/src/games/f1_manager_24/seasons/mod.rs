//! Starting a career in a season of a career type (mechanism B): the stock New Career makes a fresh career, and the
//! launcher rewrites its save into the season from the season database the build made.

pub mod advance;
#[cfg(test)]
mod advance_tests;
pub mod allocation;
#[cfg(test)]
mod allocation_tests;
mod bonuses;
#[cfg(test)]
mod bonuses_tests;
mod cadillac;
#[cfg(test)]
mod cadillac_tests;
pub mod custom_team;
pub mod dates;
pub mod engineers;
#[cfg(test)]
mod engineers_tests;
pub mod figures;
#[cfg(test)]
mod figures_tests;
mod history;
#[cfg(test)]
mod history_tests;
pub(super) mod juniors;
#[cfg(test)]
mod juniors_tests;
pub mod routes;
mod second_season;
#[cfg(test)]
mod second_season_tests;
pub mod shift;
mod staff_ids;
#[cfg(test)]
mod staff_ids_tests;
pub mod start;
#[cfg(test)]
mod tests;

pub use start::{Of, Started, career_of, start};
