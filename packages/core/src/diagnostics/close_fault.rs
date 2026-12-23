//! A fault F1 25 ran into while it closed, after its window was asked to close or it quit from its menu.

use crate::diagnostics::known_problems::log_time;

const CLOSE_ASKED: [&str; 2] = [
    "[crash] the game's window got ",
    "[crash] the game's app state is exiting",
];
const STALL_REPORT: &str = "[stall] load-stall report ";

/// How long after it was asked for a fault still belongs to the close (`CLOSE_MS` in
/// native/src/core/diagnostics/crash/exit_logic.hpp), and how long before it a fault may be why the player closed
/// the game.
const CLOSE_SECS: f64 = 60.0;

/// Follows one game process's loader log, line by line.
#[derive(Debug, Default)]
pub(super) struct CloseWatch {
    asked: Option<f64>,
    last_fault: Option<f64>,
    fault_led_to_close: bool,
    stall_reported_before_close: bool,
    first_fault_in_close: Option<String>,
}

impl CloseWatch {
    pub(super) fn line(&mut self, line: &str) {
        if line.contains(STALL_REPORT) {
            self.stall_reported_before_close |= self.asked.is_none();
            return;
        }
        let Some(now) = log_time(line) else {
            return;
        };
        if CLOSE_ASKED.iter().any(|c| line.contains(c)) {
            self.close(now);
        } else if let Some(at) = fault_at(line) {
            if self.asked.is_some_and(|asked| within(asked, now)) && self.first_fault_in_close.is_none() {
                self.first_fault_in_close = Some(at);
            }
            self.last_fault = Some(now);
        }
    }

    fn close(&mut self, now: f64) {
        if self.asked.is_some_and(|asked| within(asked, now)) {
            return;
        }
        self.asked = Some(now);
        self.fault_led_to_close = self.last_fault.is_some_and(|fault| within(fault, now));
        self.first_fault_in_close = None;
    }

    /// Where the game faulted on its way out, unless a fault or a reported stall came before the close.
    pub(super) fn fault(self) -> Option<String> {
        if self.fault_led_to_close || self.stall_reported_before_close {
            return None;
        }
        let ended_in_close = within(self.asked?, self.last_fault?);
        self.first_fault_in_close.filter(|_| ended_in_close)
    }
}

fn within(from: f64, to: f64) -> bool {
    (0.0..=CLOSE_SECS).contains(&(to - from))
}

/// The module and offset, or the address outside any module, a `[crash]` exception line names.
fn fault_at(line: &str) -> Option<String> {
    let (_, text) = line.split_once("[crash] ")?;
    let numbered = text.starts_with('#');
    if !numbered && !text.starts_with("first-chance ") && !text.starts_with("unhandled ") {
        return None;
    }
    let (_, place) = text.split_once(if numbered { " after load, at " } else { ") at " })?;
    let Some((module, rest)) = place.split_once("+0x") else {
        return place.split_whitespace().next().map(str::to_owned);
    };
    let offset: String = rest.chars().take_while(char::is_ascii_hexdigit).collect();
    Some(format!("{module}+0x{offset}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLOSE: &str = "2026-12-22 22:26:52.263 [ 3076] [crash] the game's window got WM_CLOSE; an exit within 60 s is \
                         that close, with no crash report";
    const NULL_CALL: &str = "2026-12-22 22:27:06.808 [12692] [crash] #1 first-chance (the game may still handle it) \
                             ACCESS_VIOLATION (0xc0000005) on thread 12692, 268 s after load, at 0x0 (no module)";
    const UNWIND: &str = "2026-12-22 22:27:07.812 [12692] [crash] #2 first-chance (the game may still handle it) \
                          ACCESS_VIOLATION (0xc0000005) on thread 12692, 269 s after load, at ntdll.dll+0x1d868";
    const STALL: &str = "2026-12-22 22:26:40.100 [21244] [stall] load-stall report 1 of at most 3: the running session \
                         has had no frame for 6.0 s; 90 thread(s) read in 12 ms; written to swofty/stall-1.txt";

    fn fault(lines: &[&str]) -> Option<String> {
        let mut watch = CloseWatch::default();
        for line in lines {
            watch.line(line);
        }
        watch.fault()
    }

    #[test]
    fn the_first_fault_after_the_close_is_named() {
        assert_eq!(fault(&[CLOSE, NULL_CALL, UNWIND]).as_deref(), Some("0x0"));
        assert_eq!(fault(&[CLOSE, UNWIND]).as_deref(), Some("ntdll.dll+0x1d868"));
        let quit = "2026-12-22 22:26:52.263 [ 3076] [crash] the game's app state is exiting, so the game is quitting; an \
                    exit within 60 s is that quit, with no crash report";
        assert_eq!(fault(&[quit, UNWIND]).as_deref(), Some("ntdll.dll+0x1d868"));
        assert_eq!(fault(&[CLOSE]), None);
        assert_eq!(fault(&[NULL_CALL]), None);
    }

    #[test]
    fn a_fault_before_the_close_is_not_the_closes() {
        let before = NULL_CALL.replace("22:27:06.808", "22:26:50.000");
        assert_eq!(fault(&[&before, CLOSE]), None);
        assert_eq!(fault(&[&before, CLOSE, UNWIND]), None);
        let survived = NULL_CALL.replace("22:27:06.808", "22:20:00.000");
        assert_eq!(
            fault(&[&survived, CLOSE, UNWIND]).as_deref(),
            Some("ntdll.dll+0x1d868")
        );
    }

    #[test]
    fn a_game_with_a_reported_stall_before_the_close_was_not_just_closed() {
        assert_eq!(fault(&[STALL, CLOSE, NULL_CALL]), None);
        assert_eq!(fault(&[CLOSE, STALL, NULL_CALL]).as_deref(), Some("0x0"));
    }

    #[test]
    fn a_fault_over_a_minute_after_the_close_is_not_the_closes() {
        let last = UNWIND.replace("22:27:07.812", "22:27:52.263");
        assert_eq!(fault(&[CLOSE, &last]).as_deref(), Some("ntdll.dll+0x1d868"));
        let late = UNWIND.replace("22:27:07.812", "22:27:52.264");
        assert_eq!(fault(&[CLOSE, &late]), None);
        assert_eq!(fault(&[CLOSE, NULL_CALL, &late]), None);
    }

    #[test]
    fn a_second_close_counts_from_its_own_time_only_once_the_first_is_over() {
        let again = CLOSE.replace("22:26:52.263", "22:27:07.000");
        assert_eq!(fault(&[CLOSE, NULL_CALL, &again, UNWIND]).as_deref(), Some("0x0"));
        let later = CLOSE.replace("22:26:52.263", "22:40:00.000");
        let fault_then = UNWIND.replace("22:27:07.812", "22:40:05.000");
        assert_eq!(
            fault(&[CLOSE, &later, &fault_then]).as_deref(),
            Some("ntdll.dll+0x1d868")
        );
    }

    #[test]
    fn every_exception_line_names_its_place() {
        for (text, at) in [
            (
                "#3 unhandled STACK_OVERFLOW (0xc00000fd) on thread 7, 5 s after load, at medal hook-v2.dll+0x1F (x+0x2)",
                "medal hook-v2.dll+0x1F",
            ),
            (
                "first-chance ACCESS_VIOLATION (0xc0000005) at F1_25.exe+0x53804e8 .tls$ fn base+0x53804d8+0x10; report \
                 cap reached, no details",
                "F1_25.exe+0x53804e8",
            ),
            (
                "unhandled ACCESS_VIOLATION (0xc0000005) at 0x1f0 (no module) reached the top-level filter; the process \
                 ends here",
                "0x1f0",
            ),
        ] {
            assert_eq!(fault_at(&format!("[crash] {text}")).as_deref(), Some(at));
        }
        for text in [
            "  reading 0x80",
            "TerminateProcess(1) on thread 7, 5 s after load",
            "  #0  ntdll.dll+0x1d868",
        ] {
            assert_eq!(fault_at(&format!("[crash] {text}")), None);
        }
    }
}
