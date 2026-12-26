//! What a loader log says about memory running out before the game ended: a graphics heap it was refused, and how
//! much of Windows' memory limit was in use.

use crate::diagnostics::known_problems::log_time;

/// What the core logs when the game could not create a graphics memory heap.
pub(crate) const HEAP_FAILURE: &str = "[render] graphics heap failure ";
const NO_MEMORY: &str = "0x8007000e";

/// The longest from a refused graphics heap to the end of the log for the refusal to count, as the core counts one
/// in a stall report (`RECENT_MS` in `graphics_heap_logic.hpp`). The game can survive one and run on.
const REFUSED_SECS: f64 = 300.0;

/// The longest from a memory reading, which the core logs once a minute, to the end of the log for it to count.
const READING_SECS: f64 = 120.0;

/// From this much of its limit in use on, Windows is nearly out of memory.
pub(crate) const NEARLY_FULL: u32 = 90;

/// Windows' memory commit and its limit in MiB, from a `[perf]` minute line that reports them.
pub(crate) fn commit(line: &str) -> Option<(u64, u64)> {
    if !line.contains("[perf] ") || !line.contains(" memory: ") {
        return None;
    }
    let (used, rest) = line.split_once(" MiB used, commit ")?.1.split_once('/')?;
    let limit: String = rest.chars().take_while(char::is_ascii_digit).collect();
    let (used, limit) = (used.trim().parse().ok()?, limit.parse().ok()?);
    (limit > 0).then_some((used, limit))
}

pub(crate) fn percent((used, limit): (u64, u64)) -> u32 {
    (used * 100 / limit).min(100) as u32
}

/// Follows one game process's loader log, line by line.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MemoryEnd {
    /// The size of the last graphics heap the game was refused, and when.
    refused: Option<(String, f64)>,
    /// How full Windows' memory limit was at the last reading, in percent, and when.
    full: Option<(u32, f64)>,
    last: Option<f64>,
}

impl MemoryEnd {
    pub(crate) fn read(log: &str) -> Self {
        let mut end = Self::default();
        log.lines().for_each(|l| end.line(l));
        end
    }

    pub(super) fn line(&mut self, line: &str) {
        let Some(now) = log_time(line) else {
            return;
        };
        self.last = Some(now);
        if let Some(commit) = commit(line) {
            self.full = Some((percent(commit), now));
        } else if let Some((_, rest)) = line.split_once(HEAP_FAILURE)
            && rest.contains(NO_MEMORY)
        {
            let size = rest
                .split_once(" of ")
                .and_then(|(_, r)| r.split_once(" returned "))
                .map_or_else(String::new, |(size, _)| size.to_owned());
            self.refused = Some((size, now));
        }
    }

    fn before_end(&self, at: f64, most: f64) -> Option<f64> {
        Some(self.last? - at).filter(|s| (0.0..=most).contains(s))
    }

    /// Whether the game was refused a graphics heap shortly before the log ends.
    pub(crate) fn refused(&self) -> bool {
        self.refused
            .as_ref()
            .is_some_and(|(_, at)| self.before_end(*at, REFUSED_SECS).is_some())
    }

    /// How full Windows' memory limit was, when it was nearly full shortly before the log ends.
    pub(crate) fn nearly_full(&self) -> Option<u32> {
        let (percent, at) = self.full?;
        (percent >= NEARLY_FULL && self.before_end(at, READING_SECS).is_some()).then_some(percent)
    }

    pub(super) fn sentence(&self) -> Option<String> {
        let full = self
            .nearly_full()
            .map(|p| format!("Windows had {p}% of its memory limit in use at the last check"));
        let refused = self.refused.as_ref().and_then(|(size, at)| {
            let secs = self.before_end(*at, REFUSED_SECS)?;
            let size = if size.is_empty() { "memory" } else { size.as_str() };
            Some(format!(
                "F1 25 couldn't get {size} for its graphics ({NO_MEMORY}) {secs:.0} s before its log ended"
            ))
        });
        match (refused, full) {
            (Some(refused), Some(full)) => Some(format!("{refused}, and {full}")),
            (refused, full) => refused.or(full),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const READING: &str = "2026-01-02 02:33:28.770 [100] [perf] last 60 s: memory: RAM 26442/32648 MiB used, commit \
                           54391/57024 MiB used; game working set 6461 MiB\n";
    const REFUSED: &str = "2026-01-02 02:33:44.519 [200] [render] graphics heap failure 1: CreateHeap of 128.0 MiB \
                           returned 0x8007000e, 0.5 s ago\n";
    const LAST: &str = "2026-01-02 02:33:59.519 [200] [stall] end of load-stall report 1\n";
    const FULL: &str = "Windows had 95% of its memory limit in use at the last check";
    const NO_HEAP: &str =
        "F1 25 couldn't get 128.0 MiB for its graphics (0x8007000e) 15 s before its log ended";

    fn sentence(log: &str) -> Option<String> {
        MemoryEnd::read(log).sentence()
    }

    #[test]
    fn a_refused_heap_and_a_nearly_full_limit_are_told() {
        assert_eq!(
            sentence(&format!("{READING}{REFUSED}{LAST}")),
            Some(format!("{NO_HEAP}, and {FULL}"))
        );
        assert_eq!(sentence(&format!("{REFUSED}{LAST}")), Some(NO_HEAP.to_owned()));
        assert_eq!(sentence(&format!("{READING}{LAST}")), Some(FULL.to_owned()));
    }

    #[test]
    fn what_was_long_before_the_end_is_not_told() {
        let later = |at: &str| LAST.replace("02:33:59", at);
        assert_eq!(
            sentence(&format!("{READING}{REFUSED}{}", later("02:36:59"))),
            Some(NO_HEAP.replace("15 s", "195 s"))
        );
        assert_eq!(
            sentence(&format!("{READING}{REFUSED}{}", later("02:50:59"))),
            None
        );
    }

    #[test]
    fn enough_memory_or_another_error_is_not_told() {
        let roomy = READING.replace("54391/", "20000/");
        assert_eq!(sentence(&format!("{READING}{roomy}{LAST}")), None);
        let lost = REFUSED.replace(NO_MEMORY, "0x887a0005");
        assert_eq!(sentence(&format!("{lost}{LAST}")), None);
        assert_eq!(sentence(""), None);
    }
}
