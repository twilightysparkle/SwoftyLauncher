//! Calls to the launcher's own server: sign-in, support and usage reports, the Time Trial boards
//! API and the integrity module it publishes.

pub mod api;
pub mod design;
pub mod http;
pub mod integrity;
pub mod pool;
pub mod sign_in;
pub mod support;
pub mod usage;
