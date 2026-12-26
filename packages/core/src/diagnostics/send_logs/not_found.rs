//! The places in the game a session's core looked for by their bytes and did not find, for `summary.txt`.
//! Each of them leaves a hook or a feature off, which nothing else in the bundle says. A place another part has
//! already hooked reads the same in the log: its bytes are no longer the ones looked for.

use std::collections::{BTreeSet, HashMap};

const VERSION: &str = "[core] version ";
const MATCHED: &str = "signature matched ";
/// The loader's line for a pattern it does not accept, which its caller then reads as no match.
const INVALID: &str = "scan: invalid pattern";
/// The end of the core's line for a scan it held back because the game's code was not unpacked yet.
const PACKED: &str = "nothing resolves in encrypted code";

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct NotFound {
    core: Option<String>,
    missing: BTreeSet<String>,
    refused: BTreeSet<String>,
    packed: BTreeSet<String>,
}

#[derive(Clone, Copy)]
enum Cause {
    Refused,
    Packed,
}

impl NotFound {
    pub(super) fn read(log: &str) -> Self {
        let mut found = Self::default();
        // The line that says why a scan failed comes right before the caller's line, on the same thread.
        let mut causes = HashMap::new();
        for line in log.lines() {
            let Some((thread, text)) = line.split_once('[').and_then(|(_, l)| l.split_once("] ")) else {
                continue;
            };
            if let Some(version) = text.strip_prefix(VERSION) {
                found.core = Some(version.trim().to_owned());
            } else if text.starts_with(INVALID) {
                causes.insert(thread, Cause::Refused);
            } else if text.contains(PACKED) {
                causes.insert(thread, Cause::Packed);
            } else if text.starts_with("scan ") {
                causes.remove(thread);
            } else if let Some(name) = unmatched(text) {
                match causes.remove(thread) {
                    Some(Cause::Refused) => found.refused.insert(name),
                    Some(Cause::Packed) => found.packed.insert(name),
                    None => found.missing.insert(name),
                };
            }
        }
        found.packed.retain(|n| !found.missing.contains(n));
        found
    }

    pub(super) fn lines(&self) -> Vec<String> {
        let core = self
            .core
            .as_ref()
            .map_or_else(|| "the core".to_owned(), |v| format!("core {v}"));
        [
            (&self.missing, "did not find, or found already hooked"),
            (&self.refused, "could not look for, the loader refuses the pattern"),
            (
                &self.packed,
                "looked too early for, the game's code was still packed; a later try is not logged when it works",
            ),
        ]
        .into_iter()
        .filter(|(names, _)| !names.is_empty())
        .map(|(names, what)| {
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            format!("{core} {what}: {}", names.join(", "))
        })
        .collect()
    }
}

/// The name in a line that says its signature did not match once, with the part of the core that asked:
/// `[assets] telemetry: Some_Name signature matched 0 time(s)`.
fn unmatched(text: &str) -> Option<String> {
    let (before, after) = text.split_once(MATCHED)?;
    let hits: u32 = after.split_once(" time")?.0.parse().ok()?;
    if hits == 1 {
        return None;
    }
    let (part, what) = before.strip_prefix('[')?.split_once("] ")?;
    let name = match what.strip_suffix('(') {
        Some(what) => what.split(": ").next()?,
        None => what.split_whitespace().next_back()?.trim_end_matches(':'),
    };
    let times = if hits == 0 {
        String::new()
    } else {
        format!(", {hits} matches")
    };
    Some(format!("{name} ({part}{times})"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = "2026-12-26 10:02:30.700 [18936] [core] version 1.13.51\n\
        2026-12-26 10:02:30.800 [18936] scan .tls$ [41 57] -> 1 hit at 0x140001000 (base+0x1000)\n\
        2026-12-26 10:02:30.801 [18936] scan .tls$ [41 56] -> 0 hits, rejected: need exactly 1\n\
        2026-12-26 10:02:30.801 [18936] [session] empty stint list guard: site_StintLaps signature matched 0 time(s)\n\
        2026-12-26 10:02:30.802 [18936] scan .tls$ [41 55] -> 2 hits (first at 0x140002000), rejected: need exactly 1\n\
        2026-12-26 10:02:30.802 [18936] [ui] Ui_Call: signature matched 2 time(s); the ui prototype stays off\n\
        2026-12-26 10:02:30.803 [18936] scan: invalid pattern '56 57 53'\n\
        2026-12-26 10:02:30.803 [  200] [events] race.start signature matched 0 time(s); hook not installed\n\
        2026-12-26 10:02:30.803 [18936] [assets] telemetry: Sess_OnResults signature matched 0 time(s)\n\
        2026-12-26 10:02:30.804 [18936] [hud-slots] customisation component key: found (signature matched 1 time(s))\n\
        2026-12-26 10:02:30.804 [18936] [boards] request redirect: off, needs Ring_Push (byte signature matched nothing \
        unique)\n";

    #[test]
    fn names_what_the_core_did_not_find_and_why() {
        assert_eq!(
            NotFound::read(LOG).lines(),
            [
                "core 1.13.51 did not find, or found already hooked: Ui_Call (ui, 2 matches), race.start (events), \
                 site_StintLaps (session)",
                "core 1.13.51 could not look for, the loader refuses the pattern: Sess_OnResults (assets)",
            ]
        );
    }

    #[test]
    fn a_name_looked_for_in_packed_code_counts_as_missing_only_when_a_later_try_fails_too() {
        let packed = "2026-12-26 10:02:30.700 [  200] [core] scan .xtls [41 57] refused: .xtls reads encrypted \
                      (entropy 7.99) on this packed build; nothing resolves in encrypted code\n\
                      2026-12-26 10:02:30.700 [  200] [ui] Ui_Call: signature matched 0 time(s)\n";
        assert_eq!(
            NotFound::read(packed).lines(),
            [
                "the core looked too early for, the game's code was still packed; a later try is not logged when it \
                 works: Ui_Call (ui)"
            ]
        );
        let later = "2026-12-26 10:02:40.700 [  200] scan .arch [41 57] -> 0 hits, rejected: need exactly 1\n\
                     2026-12-26 10:02:40.700 [  200] [ui] Ui_Call: signature matched 0 time(s)\n";
        assert_eq!(
            NotFound::read(&format!("{packed}{later}")).lines(),
            ["the core did not find, or found already hooked: Ui_Call (ui)"]
        );
    }

    #[test]
    fn a_log_with_every_name_found_says_nothing() {
        let log = "2026-12-26 10:02:30.700 [18936] [core] version 1.13.51\n\
                   2026-12-26 10:02:30.804 [18936] [hud-slots] customisation component key: found (signature matched \
                   1 time(s))\n";
        assert!(NotFound::read(log).lines().is_empty());
        let missing = log.replace("found (signature matched 1", "missing (signature matched 0");
        assert_eq!(
            NotFound::read(&missing).lines(),
            ["core 1.13.51 did not find, or found already hooked: customisation component key (hud-slots)"]
        );
    }
}
