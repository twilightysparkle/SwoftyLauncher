//! The wall clock as the launcher reads it.

use std::time::{SystemTime, UNIX_EPOCH};

/// Seconds since the Unix epoch on this computer's clock; 0 for a clock set before 1970.
pub fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}
