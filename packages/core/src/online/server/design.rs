//! The redesign trial: which players the server puts on the design build, and what they think of it.
//!
//! A share of installs, picked by their install id so the same install always gets the same answer, and every
//! signed-in member the server invites (staff and addon creators) follow the design line of launcher builds,
//! unless they went back to the normal launcher.

use std::time::Duration;

use serde::Deserialize;

use super::http;
use crate::catalog::base_url;

const TIMEOUT: Duration = Duration::from_secs(15);
const LIMIT: u64 = 16 << 10;

/// The server's answer on the trial.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Invite {
    /// The share of installs on the design, 0 to 100.
    #[serde(default)]
    pub percent: f32,
    /// The signed-in member is invited whatever their install.
    #[serde(default)]
    pub invited: bool,
    /// False when the server couldn't tell whether the member is invited right now.
    #[serde(default = "yes")]
    pub known: bool,
}

fn yes() -> bool {
    true
}

impl Invite {
    /// Whether the install `install` is on the design: drawn into the share, or invited. `None` when the server
    /// couldn't tell for a member who isn't drawn.
    pub fn includes(&self, install: Option<&str>) -> Option<bool> {
        let drawn = install.is_some_and(|id| drawn(id, self.percent));
        match (drawn, self.invited, self.known) {
            (true, _, _) | (_, true, _) => Some(true),
            (false, false, true) => Some(false),
            (false, false, false) => None,
        }
    }
}

/// Whether `install` falls in the first `percent` of installs: its id's first eight hex digits pick one of
/// 10,000 places.
pub fn drawn(install: &str, percent: f32) -> bool {
    let Some(place) = install
        .get(..8)
        .and_then(|head| u32::from_str_radix(head, 16).ok())
        .map(|n| n % 10_000)
    else {
        return false;
    };
    let cut = (percent.clamp(0., 100.) * 100.).round() as u32;
    place < cut
}

/// Asks the server about the trial, with the session `token` when signed in.
pub fn invite(token: Option<&str>) -> Result<Invite, String> {
    ask(token).map_err(|e| format!("the redesign trial: {e}"))
}

fn ask(token: Option<&str>) -> Result<Invite, String> {
    let url = format!("{}/v1/launcher/design", base_url());
    let answer = http::call("GET", &url, token, None, TIMEOUT, LIMIT)?;
    if !answer.ok() {
        return Err(format!("{url} answered HTTP {}", answer.status));
    }
    serde_json::from_slice(&answer.body).map_err(|e| format!("{url}: {e}"))
}

/// What a player said about the design.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Feedback {
    pub install: Option<String>,
    pub version: String,
    /// One to five, from the saddest face to the happiest; none for a choice made in Settings.
    pub rating: Option<u8>,
    /// `keep` or `revert`.
    pub choice: &'static str,
    /// `survey` or `settings`.
    pub source: &'static str,
    /// How long the player has used the design.
    pub seconds: u64,
}

/// Sends `feedback`, with the session `token` when signed in.
pub fn send_feedback(token: Option<&str>, feedback: &Feedback) -> Result<(), String> {
    let url = format!("{}/v1/launcher/design/feedback", base_url());
    let body = serde_json::to_vec(feedback).map_err(|e| e.to_string())?;
    let answer = http::call(
        "POST",
        &url,
        token,
        Some(("application/json", &body)),
        TIMEOUT,
        LIMIT,
    )?;
    if answer.ok() {
        Ok(())
    } else {
        Err(format!("{url} answered HTTP {}", answer.status))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_draw_takes_the_share_asked_for() {
        assert!(drawn("00000000aaaaaaaaaaaaaaaaaaaaaaaa", 1.));
        assert!(drawn("00000063aaaaaaaaaaaaaaaaaaaaaaaa", 1.));
        assert!(!drawn("00000064aaaaaaaaaaaaaaaaaaaaaaaa", 1.));
        assert!(!drawn("00000000aaaaaaaaaaaaaaaaaaaaaaaa", 0.));
        assert!(drawn("ffffffffaaaaaaaaaaaaaaaaaaaaaaaa", 100.));
        assert!(!drawn("zz", 100.));
        let share = (0..100_000u32)
            .filter(|i| drawn(&format!("{:08x}{:024x}", i.wrapping_mul(2_654_435_761), 0), 1.))
            .count();
        assert!((800..1200).contains(&share), "{share}");
    }

    #[test]
    fn an_invited_member_is_in_and_an_unknown_answer_is_no_answer() {
        let out = "ffffffffaaaaaaaaaaaaaaaaaaaaaaaa";
        let invite = |invited, known| Invite {
            percent: 1.,
            invited,
            known,
        };
        assert_eq!(invite(true, true).includes(Some(out)), Some(true));
        assert_eq!(invite(false, true).includes(Some(out)), Some(false));
        assert_eq!(invite(false, false).includes(Some(out)), None);
        assert_eq!(
            invite(false, false).includes(Some("00000000aaaaaaaaaaaaaaaaaaaaaaaa")),
            Some(true)
        );
        assert_eq!(invite(false, true).includes(None), Some(false));
    }

    #[test]
    fn the_answer_reads_with_missing_fields() {
        let i: Invite = serde_json::from_str(r#"{"percent": 1.5}"#).unwrap();
        assert_eq!((i.percent, i.invited, i.known), (1.5, false, true));
    }
}
