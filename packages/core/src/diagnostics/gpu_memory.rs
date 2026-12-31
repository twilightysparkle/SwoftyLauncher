//! How far a session went over the graphics memory Windows gave it, read from the minute lines the core writes to
//! loader.log, and whether that is worth telling the player before the next Play.

use std::collections::BTreeSet;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::session::{Ending, SessionEnd};

/// The record in the session folder.
pub const FILE: &str = "gpu_memory.json";

/// Use above this share of the memory Windows gave, in percent, counts as over.
const OVER_PERCENT: u64 = 130;

/// From this long over on, a session that ended badly is told about.
const WARN_SECS: u64 = 300;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GpuMemory {
    /// The highest use, taken from the readings over the limit when there are any, and what Windows gave then.
    pub used_mib: u64,
    pub budget_mib: u64,
    pub seconds_over: u64,
    /// The game was frozen or not responding when its log ended.
    #[serde(default)]
    pub hung: bool,
}

/// The notice a player closed: the session it was about and the add-ons that were on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dismissed {
    pub session: String,
    pub addons: BTreeSet<String>,
}

fn over(used: u64, budget: u64) -> bool {
    used.saturating_mul(100) > budget.saturating_mul(OVER_PERCENT)
}

/// Each adapter's used and budget on a `[perf]` memory line.
fn adapters(line: &str) -> impl Iterator<Item = (u64, u64)> + '_ {
    line.split("VRAM gpu ").skip(1).filter_map(|part| {
        let (figures, _) = part.split_once(" MiB local used/budget")?;
        let (used, budget) = figures.rsplit_once(' ')?.1.split_once('/')?;
        let (used, budget) = (used.parse().ok()?, budget.parse().ok()?);
        (budget > 0).then_some((used, budget))
    })
}

impl GpuMemory {
    /// None when the log holds no reading.
    pub fn from_log(log: &str) -> Option<Self> {
        let mut seen: Option<(bool, u64, u64)> = None;
        let (mut seconds_over, mut frozen, mut silent) = (0, false, false);
        for line in log.lines() {
            if line.contains("[frozen] no frame for ") {
                frozen = true;
            } else if line.contains("[frozen] the game draws again") {
                frozen = false;
            } else if line.contains("[start] the game window does not respond") {
                silent = true;
            } else if line.contains("[start] the game window answers again") {
                silent = false;
            }
            let Some((_, rest)) = line.split_once("[perf] last ") else {
                continue;
            };
            let Some((secs, rest)) = rest.split_once(" s: memory:") else {
                continue;
            };
            let mut any_over = false;
            for (used, budget) in adapters(rest) {
                let is_over = over(used, budget);
                any_over |= is_over;
                if seen.is_none_or(|(o, u, _)| (is_over, used) > (o, u)) {
                    seen = Some((is_over, used, budget));
                }
            }
            if any_over {
                seconds_over += secs.parse::<u64>().unwrap_or_default();
            }
        }
        seen.map(|(_, used_mib, budget_mib)| Self {
            used_mib,
            budget_mib,
            seconds_over,
            hung: frozen || silent,
        })
    }

    /// Records what `session`'s loader.log shows.
    pub fn record(session: &Path) -> crate::Result<()> {
        let Ok(log) = std::fs::read(session.join("loader.log")) else {
            return Ok(());
        };
        match Self::from_log(&String::from_utf8_lossy(&log)) {
            Some(memory) => crate::write_json(&session.join(FILE), &memory),
            None => Ok(()),
        }
    }

    /// Whether the session ran over for long enough and ended badly: a crash, a close that faulted, or an end
    /// while the game hung. A game that was only stopped or closed says nothing.
    pub fn warns(&self, end: &SessionEnd) -> bool {
        let badly = match end.end {
            Ending::Crash | Ending::ClosedFault => true,
            Ending::Quit => false,
            Ending::Stopped | Ending::Unknown => self.hung,
        };
        badly && self.seconds_over >= WARN_SECS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn minute(used: u64) -> String {
        format!(
            "[12:00:00.000] [perf] last 60 s: memory: RAM 9000/16000 MiB used, commit 9000/30000 MiB used; VRAM gpu 0 \
             {used}/6908 MiB local used/budget, 300/8000 MiB shared; VRAM gpu 1 12/400 MiB local used/budget, 0/8000 \
             MiB shared\n"
        )
    }

    fn end(end: Ending) -> SessionEnd {
        SessionEnd {
            end,
            exit_code: None,
            crash_code: None,
            fault: None,
            reason: String::new(),
        }
    }

    #[test]
    fn counts_the_time_over_and_keeps_the_highest_use() {
        let log = [minute(5000), minute(12657), minute(9500), minute(8980)].concat();
        let m = GpuMemory::from_log(&log).unwrap();
        assert_eq!(
            m,
            GpuMemory {
                used_mib: 12657,
                budget_mib: 6908,
                seconds_over: 120,
                hung: false,
            }
        );
        assert_eq!(GpuMemory::from_log("[core] no readings"), None);
        assert_eq!(
            GpuMemory::from_log("[perf] last 60 s: memory: VRAM unavailable"),
            None
        );
    }

    #[test]
    fn exactly_the_limit_is_not_over() {
        assert!(!over(1300, 1000));
        assert!(over(1301, 1000));
    }

    #[test]
    fn a_hang_counts_only_while_it_lasts() {
        let frozen =
            minute(9500) + "[frozen] no frame for 30.0 s: the player is told that the game has frozen\n";
        assert!(GpuMemory::from_log(&frozen).unwrap().hung);
        let back = frozen + "[frozen] the game draws again or is closing: the line is gone\n";
        assert!(!GpuMemory::from_log(&back).unwrap().hung);
        let silent = minute(9500) + "[start] the game window does not respond (Windows' own check)\n";
        assert!(GpuMemory::from_log(&silent).unwrap().hung);
        let stopped = silent.clone()
            + "[start] the game window watch stops with the window still silent after 61.0 s\n";
        assert!(GpuMemory::from_log(&stopped).unwrap().hung);
        let answered = silent + "[start] the game window answers again, said as the watch stops\n";
        assert!(!GpuMemory::from_log(&answered).unwrap().hung);
    }

    #[test]
    fn only_a_bad_end_after_five_minutes_over_warns() {
        let over_for = |seconds_over, hung| GpuMemory {
            used_mib: 12657,
            budget_mib: 6908,
            seconds_over,
            hung,
        };
        let m = over_for(300, false);
        assert!(m.warns(&end(Ending::Crash)));
        assert!(m.warns(&end(Ending::ClosedFault)));
        for quiet in [Ending::Quit, Ending::Stopped, Ending::Unknown] {
            assert!(!m.warns(&end(quiet)), "{quiet:?}");
        }
        assert!(over_for(300, true).warns(&end(Ending::Stopped)));
        assert!(over_for(300, true).warns(&end(Ending::Unknown)));
        assert!(!over_for(300, true).warns(&end(Ending::Quit)));
        assert!(!over_for(240, false).warns(&end(Ending::Crash)));
    }
}
