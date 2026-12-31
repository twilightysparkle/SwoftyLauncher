//! How often one add-on may act through the launcher API.

use std::collections::HashMap;
use std::time::{Duration, Instant};

pub const ACTIVITY_EVERY: Duration = Duration::from_secs(5);
pub const OPEN_EVERY: Duration = Duration::from_secs(2);
pub const INVITE_WINDOW: Duration = Duration::from_secs(60);
pub const INVITES_PER_WINDOW: usize = 5;
pub const INVITE_FRIEND_EVERY: Duration = Duration::from_secs(30);

#[derive(Debug, Default)]
pub struct Limits {
    opened: HashMap<String, Instant>,
    invited: HashMap<String, Vec<(String, Instant)>>,
}

fn left(since: Instant, every: Duration, now: Instant) -> Option<u64> {
    let passed = now.saturating_duration_since(since);
    (passed < every).then(|| (every - passed).as_secs().max(1))
}

impl Limits {
    /// The seconds to wait when the add-on may not open a page yet.
    pub fn open(&mut self, addon: &str, now: Instant) -> Result<(), u64> {
        if let Some(wait) = self.opened.get(addon).and_then(|at| left(*at, OPEN_EVERY, now)) {
            return Err(wait);
        }
        self.opened.insert(addon.to_owned(), now);
        Ok(())
    }

    pub fn invite(&mut self, addon: &str, friend: &str, now: Instant) -> Result<(), u64> {
        let sent = self.invited.entry(addon.to_owned()).or_default();
        sent.retain(|(_, at)| left(*at, INVITE_WINDOW, now).is_some());
        let again = sent
            .iter()
            .filter(|(to, _)| to == friend)
            .filter_map(|(_, at)| left(*at, INVITE_FRIEND_EVERY, now))
            .max();
        if let Some(wait) = again {
            return Err(wait);
        }
        if sent.len() >= INVITES_PER_WINDOW {
            let oldest = sent.first().and_then(|(_, at)| left(*at, INVITE_WINDOW, now));
            return Err(oldest.unwrap_or(1));
        }
        sent.push((friend.to_owned(), now));
        Ok(())
    }
}
