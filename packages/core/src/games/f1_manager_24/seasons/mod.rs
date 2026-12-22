//! Starting a career in a season of a career type (mechanism B): the stock New Career makes a fresh career, and the
//! launcher rewrites its save into the season from the season database the build made.

pub mod advance;
#[cfg(test)]
mod advance_tests;
pub mod custom_team;
pub mod dates;
pub(super) mod juniors;
#[cfg(test)]
mod juniors_tests;
pub mod routes;
pub mod shift;
pub mod start;
#[cfg(test)]
mod tests;

pub use start::{Of, Started, career_of, start};
