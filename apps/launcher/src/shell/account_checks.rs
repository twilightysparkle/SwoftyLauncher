//! When the signed-in account is checked with the server, so a role given or taken away shows soon.

use std::time::{Duration, Instant};

use swofty_core::online::server::pool::spread;

/// While the player looks at the launcher.
const HERE: Duration = Duration::from_secs(60);
/// While they don't, or a game runs.
const AWAY: Duration = Duration::from_secs(5 * 60);
/// While they expect a change, and once they come back to the launcher.
const QUICK: Duration = Duration::from_secs(10);
/// How long a change is expected after a payment page was opened, and after a payment was claimed.
const AFTER_CHECKOUT: Duration = Duration::from_secs(5 * 60);
const AFTER_CLAIM: Duration = Duration::from_secs(2 * 60);

/// What a player did to pay for perks, whose role then comes soon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Payment {
    /// They opened a payment page in the browser.
    PageOpened,
    /// They claimed an earlier payment for the account.
    Claimed,
}

#[derive(Debug, Default)]
pub(crate) struct Checks {
    last: Option<Instant>,
    /// What [`HERE`] and [`AWAY`] are stretched by until the next check, so that not everybody asks together.
    stretch: Option<f64>,
    was_away: bool,
    /// The player came back since the last check.
    back: bool,
    at_once: bool,
    expected_until: Option<Instant>,
}

impl Checks {
    /// The next check comes at once: the player asked for it.
    pub(crate) fn at_once(&mut self) {
        self.at_once = true;
    }

    pub(crate) fn after(&mut self, payment: Payment, now: Instant) {
        let until = match payment {
            Payment::PageOpened => now + AFTER_CHECKOUT,
            Payment::Claimed => {
                self.at_once();
                now + AFTER_CLAIM
            }
        };
        self.expected_until = self.expected_until.max(Some(until));
    }

    /// Whether to check now. `away`: the player isn't looking at the launcher; `waiting`: they look at the page that
    /// says they have no access.
    pub(crate) fn due(&mut self, now: Instant, away: bool, waiting: bool) -> bool {
        let last = *self.last.get_or_insert(now);
        self.back |= self.was_away && !away;
        self.was_away = away;
        let stretch = *self
            .stretch
            .get_or_insert_with(|| spread(HERE).div_duration_f64(HERE));
        let expected = self.expected_until.is_some_and(|until| now < until);
        let wait = if expected || waiting || self.back {
            QUICK
        } else if away {
            AWAY.mul_f64(stretch)
        } else {
            HERE.mul_f64(stretch)
        };
        if !self.at_once && now.saturating_duration_since(last) < wait {
            return false;
        }
        *self = Self {
            last: Some(now),
            was_away: away,
            expected_until: self.expected_until.filter(|_| expected),
            ..Self::default()
        };
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The seconds in `0..end` at which a check runs, looked at each second.
    fn checks(c: &mut Checks, start: Instant, end: u64, away: bool, waiting: bool) -> Vec<u64> {
        (0..end)
            .filter(|s| c.due(start + Duration::from_secs(*s), away, waiting))
            .collect()
    }

    fn started() -> (Checks, Instant) {
        let (mut c, now) = (Checks::default(), Instant::now());
        assert!(!c.due(now, false, false));
        (c, now)
    }

    fn apart(times: &[u64], least: u64, most: u64) -> bool {
        times.windows(2).all(|w| (least..=most).contains(&(w[1] - w[0])))
    }

    #[test]
    fn it_checks_about_once_a_minute_and_less_while_the_player_is_away() {
        let (mut c, now) = started();
        let here = checks(&mut c, now, 600, false, false);
        assert!(here.len() >= 7 && apart(&here, 60, 79), "{here:?}");
        let (mut c, now) = started();
        let away = checks(&mut c, now, 1800, true, false);
        assert!(away.len() >= 4 && apart(&away, 300, 391), "{away:?}");
    }

    #[test]
    fn coming_back_checks_soon_and_only_once() {
        let (mut c, now) = started();
        assert!(checks(&mut c, now, 200, true, false).is_empty());
        let back = checks(&mut c, now + Duration::from_secs(200), 60, false, false);
        assert_eq!(back, [0]);
    }

    #[test]
    fn the_page_without_access_checks_every_ten_seconds() {
        let (mut c, now) = started();
        assert_eq!(checks(&mut c, now, 45, false, true), [10, 20, 30, 40]);
    }

    #[test]
    fn a_refresh_checks_at_once() {
        let (mut c, now) = started();
        c.at_once();
        assert_eq!(checks(&mut c, now, 30, false, false), [0]);
    }

    #[test]
    fn after_a_checkout_it_checks_every_ten_seconds_for_five_minutes_also_behind_the_browser() {
        let (mut c, now) = started();
        c.after(Payment::PageOpened, now);
        let times = checks(&mut c, now, 700, true, false);
        let quick: Vec<u64> = times.iter().copied().filter(|t| *t < 300).collect();
        assert_eq!(quick, (1..30).map(|n| n * 10).collect::<Vec<_>>());
        assert_eq!(times.len() - quick.len(), 1, "{times:?}");
    }

    #[test]
    fn after_a_claim_it_checks_at_once_and_every_ten_seconds_for_two_minutes() {
        let (mut c, now) = started();
        c.after(Payment::Claimed, now);
        let times = checks(&mut c, now, 300, false, false);
        let quick: Vec<u64> = times.iter().copied().filter(|t| *t < 120).collect();
        assert_eq!(quick, (0..12).map(|n| n * 10).collect::<Vec<_>>());
        assert!(times[quick.len()] >= 170, "{times:?}");
    }

    #[test]
    fn a_claim_does_not_cut_a_checkouts_five_minutes_short() {
        let (mut c, now) = started();
        c.after(Payment::PageOpened, now);
        c.after(Payment::Claimed, now);
        assert_eq!(checks(&mut c, now, 300, false, false).len(), 30);
    }
}
