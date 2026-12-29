//! How a session's game ended, read from its exit code, who stopped it and what the mod loader saw.

use crate::diagnostics::launch::LoaderSeen;
use crate::session::{CORE_STOPPED_LOAD, Ending, NOT_RESPONDING, SessionEnd, crash_code};

/// The code F1 25 ends with after it asked the EA app to start it again (0xfffffffe).
const HANDED_OVER: u32 = 0xffff_fffe;
const SECOND_UNREAD: &str = "F1 25 handed over to a second F1 25, whose exit code the session could not read";

impl SessionEnd {
    /// [`SessionEnd::resolve`] for a session a `second` F1 25 followed on: when the first only handed over to it, its
    /// code says nothing of how the game ended, and the second's loader log decides, or nothing does.
    pub fn resolve_relaunched(
        code: Option<i32>,
        unread: &str,
        stopped: Option<&str>,
        loader: Option<&LoaderSeen>,
        second: bool,
    ) -> Self {
        let handed_over = |c: Option<u32>| second && c == Some(HANDED_OVER);
        let first = handed_over(code.map(|c| c as u32));
        let mut loader = loader.cloned();
        let stub = handed_over(loader.as_ref().and_then(|l| l.stub_exit));
        if let Some(l) = loader.as_mut().filter(|_| stub) {
            l.stub_exit = None;
        }
        match first || stub {
            true => Self::resolve(None, SECOND_UNREAD, stopped, loader.as_ref()),
            false => Self::resolve(code, unread, stopped, loader.as_ref()),
        }
    }

    /// `code` is the exit code the session read, or None with `unread`
    /// saying why it could not. The session launcher's line in the loader
    /// log gives the game's own code, which the session lacks when the EA
    /// app started the game and gets only the low byte of under Proton.
    /// `stopped` says who closed the game on purpose.
    pub fn resolve(
        code: Option<i32>,
        unread: &str,
        stopped: Option<&str>,
        loader: Option<&LoaderSeen>,
    ) -> Self {
        let loader = loader.cloned().unwrap_or_default();
        let code = loader.stub_exit.map(|c| c as i32).or(code);
        let end = |end, crash_code, reason: String| Self {
            end,
            exit_code: code,
            crash_code,
            fault: None,
            reason,
        };
        let closed_fault = |crash_code, at: &str, how: String| Self {
            fault: Some(at.to_owned()),
            ..end(
                Ending::ClosedFault,
                Some(crash_code),
                format!("F1 25 was closed and faulted on the way out at {at}; {how}"),
            )
        };
        let named = |x: u32| {
            crate::diagnostics::crash::fatal_name(x)
                .map(|n| format!("{n}, "))
                .unwrap_or_default()
        };
        // A heap error that came first is the cause; what other threads ran into after it is not.
        let unhandled = loader
            .heap_error
            .as_ref()
            .and_then(|h| h.exception)
            .or(loader.unhandled);
        let after_heap_error = |then: String| match &loader.heap_error {
            Some(h) => format!("{}; {then}", h.sentence()),
            None => match loader.memory.sentence() {
                Some(memory) => format!("{memory}; {then}"),
                None => then,
            },
        };
        if loader.fatal_zero_exit {
            return end(
                Ending::Crash,
                unhandled,
                after_heap_error("F1 25 closed after a fatal exception and reported exit code 0".into()),
            );
        }
        let Some(c) = code else {
            return match (stopped, unhandled) {
                (Some(who), _) => end(Ending::Stopped, None, format!("{who}; {unread}")),
                (None, Some(x)) if let Some(at) = &loader.close_fault => {
                    closed_fault(x, at, unread.to_owned())
                }
                (None, Some(x)) => end(
                    Ending::Crash,
                    Some(x),
                    after_heap_error(format!(
                        "the mod loader saw an unhandled exception ({}{x:#010x}); {unread}",
                        named(x)
                    )),
                ),
                (None, None) if loader.low_disk => end(
                    Ending::Crash,
                    None,
                    format!("F1 25 closed after its Insufficient Storage dialog; {unread}"),
                ),
                (None, None) if loader.close_asked => {
                    end(Ending::Quit, None, format!("F1 25 was closed; {unread}"))
                }
                (None, None) => end(Ending::Unknown, None, unread.to_owned()),
            };
        };
        if let Some(who) = stopped {
            return end(
                Ending::Stopped,
                None,
                format!("{who}; F1 25 exited with code {c}"),
            );
        }
        if c == 0 {
            return end(Ending::Quit, None, "F1 25 exited with code 0".into());
        }
        if c == CORE_STOPPED_LOAD && loader.attached && loader.unhandled.is_none() {
            return end(
                Ending::Stopped,
                None,
                format!(
                    "the core closed F1 25 at the session load (exit code {c}) instead of letting it crash: the save \
                     or replay names a grid, a list or a track this build doesn't have, and loader.log's [era] line says which"
                ),
            );
        }
        if c == crate::saves::launcher::EXIT && loader.attached && loader.unhandled.is_none() {
            return end(
                Ending::Stopped,
                None,
                format!(
                    "the core closed F1 25 before the title screen because launcher saves could not be used (exit \
                     code {c}); no save was read or written. Play once with your Steam saves, or turn off Use \
                     launcher saves for the profile; loader.log's [saves] lines say why"
                ),
            );
        }
        let crash = unhandled.or_else(|| crash_code(c as u32).then_some(c as u32));
        if let (Some(at), Some(x), false) = (&loader.close_fault, crash, loader.low_disk) {
            return closed_fault(x, at, format!("it exited with code {c}"));
        }
        if let Some(x) = unhandled {
            return end(
                Ending::Crash,
                Some(x),
                after_heap_error(format!(
                    "the mod loader saw an unhandled exception ({}{x:#010x}), then F1 25 exited with code {c}",
                    named(x)
                )),
            );
        }
        let u = c as u32;
        if loader.low_disk {
            return end(
                Ending::Crash,
                None,
                format!("F1 25 closed with code {c} after its Insufficient Storage dialog"),
            );
        }
        if let Some(sentence) = crate::diagnostics::fast_fail::sentence(u) {
            return end(Ending::Crash, Some(u), after_heap_error(sentence));
        }
        if u == NOT_RESPONDING {
            return end(
                Ending::Crash,
                Some(u),
                after_heap_error(format!("F1 25 was closed while it wasn't responding ({u:#010x})")),
            );
        }
        if crash_code(u) {
            return end(
                Ending::Crash,
                Some(u),
                after_heap_error(format!("F1 25 exited with a crash code ({}{u:#010x})", named(u))),
            );
        }
        if loader.close_asked {
            return end(
                Ending::Quit,
                None,
                format!("F1 25 was closed and exited with code {c} on the way out"),
            );
        }
        let seen = if loader.attached {
            "the mod loader saw no unhandled exception"
        } else {
            "the mod loader was not attached to see why"
        };
        let reason = if c == -1 {
            format!(
                "F1 25 ended itself with code -1, which its crash handler uses and which it also leaves when \
                 it fails while closing; {seen}"
            )
        } else {
            format!("F1 25 exited with code {c} ({u:#x}); {seen}")
        };
        end(Ending::Unknown, None, reason)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::{STOP_FILE, SessionRecord, request_stop};

    fn seen(log: &str) -> LoaderSeen {
        LoaderSeen::scan(log)
    }

    const ATTACHED: &str = "swofty loader (version.dll proxy) attached, pid 15228\n";
    const UNHANDLED: &str = "[22104] [crash] unhandled ACCESS_VIOLATION (0xc0000005) at F1_25.exe+0xb9ae23 \
                                 reached the top-level filter; passing it to the game's filter\n";

    #[test]
    fn a_game_the_ea_app_started_again_is_judged_by_the_second() {
        let handed = Some(HANDED_OVER as i32);
        let resolve = |code, loader: Option<&LoaderSeen>, second| {
            SessionEnd::resolve_relaunched(code, "unread", None, loader, second)
        };
        let alone = resolve(handed, None, false);
        assert_eq!(alone, SessionEnd::resolve(handed, "unread", None, None));
        assert_eq!(alone.end, Ending::Crash, "with no second game nothing changes");

        let plain = resolve(handed, None, true);
        assert_eq!((plain.end, plain.exit_code), (Ending::Unknown, None));
        assert!(plain.reason.contains("second F1 25"), "{}", plain.reason);

        let seen = |l: LoaderSeen| LoaderSeen { attached: true, ..l };
        let crashed = seen(LoaderSeen {
            unhandled: Some(0xc000_0005),
            stub_exit: Some(HANDED_OVER),
            ..LoaderSeen::default()
        });
        for code in [handed, Some(254), None] {
            let end = resolve(code, Some(&crashed), true);
            assert_eq!((end.end, end.crash_code), (Ending::Crash, Some(0xc000_0005)));
        }
        let closed = seen(LoaderSeen {
            close_asked: true,
            ..LoaderSeen::default()
        });
        assert_eq!(resolve(handed, Some(&closed), true).end, Ending::Quit);
        let quit = seen(LoaderSeen {
            stub_exit: Some(0),
            ..LoaderSeen::default()
        });
        assert_eq!(
            resolve(handed, Some(&quit), true).end,
            Ending::Quit,
            "its own code is known"
        );

        let crash = Some(0xc000_0005_u32 as i32);
        assert_eq!(
            resolve(crash, None, true).end,
            Ending::Crash,
            "another code still counts"
        );
        let stopped = SessionEnd::resolve_relaunched(handed, "unread", Some("Stop"), None, true);
        assert_eq!(stopped.end, Ending::Stopped);
    }

    #[test]
    fn a_crash_needs_a_crash_code_or_an_unhandled_exception() {
        let crashed = format!("{ATTACHED}{UNHANDLED}[stub] [offline] game exited with code 4294967295\n");
        let end = SessionEnd::resolve(Some(-1), "", None, Some(&seen(&crashed)));
        assert_eq!(
            (end.end, end.exit_code, end.crash_code),
            (Ending::Crash, Some(-1), Some(0xc000_0005))
        );
        assert!(
            end.reason.contains("access violation, 0xc0000005"),
            "{}",
            end.reason
        );

        let end = SessionEnd::resolve(Some(-1073740791), "", None, None);
        assert_eq!((end.end, end.crash_code), (Ending::Crash, Some(0xc000_0409)));
        assert_eq!(
            end.reason,
            "F1 25 stopped itself after detecting a corrupted stack or an invalid call (0xc0000409)"
        );
        for code in [0xc0e9_0002u32, 0xcfff_ffff, 0xc000_001d, 0x8000_0003] {
            assert_eq!(
                SessionEnd::resolve(Some(code as i32), "", None, None).end,
                Ending::Crash
            );
        }

        let quit_late =
            format!("{ATTACHED}[crash] TerminateProcess(4294967295) on thread 39612, 2916 s after load\n");
        let end = SessionEnd::resolve(Some(-1), "", None, Some(&seen(&quit_late)));
        assert_eq!(
            (end.end, end.exit_code, end.crash_code),
            (Ending::Unknown, Some(-1), None)
        );
        assert!(
            end.reason.contains("saw no unhandled exception"),
            "{}",
            end.reason
        );
        let end = SessionEnd::resolve(Some(-1), "", None, None);
        assert!(end.reason.contains("not attached"), "{}", end.reason);
        let full = format!(
            "{ATTACHED}[3820] dialog shown: Insufficient Storage: 652/2048 MiB available on 'C:\\', please free \
                 some space.\n[stub] [offline] game exited with code 4294967295\n"
        );
        let end = SessionEnd::resolve(Some(-1), "", None, Some(&seen(&full)));
        assert_eq!((end.end, end.crash_code), (Ending::Crash, None));
        assert!(end.reason.contains("Insufficient Storage"), "{}", end.reason);
        let end = SessionEnd::resolve(None, "no code", None, Some(&seen(&full)));
        assert_eq!(end.end, Ending::Crash);
        let stopped = SessionEnd::resolve(
            Some(-1),
            "",
            Some("Stop in the launcher closed F1 25"),
            Some(&seen(&full)),
        );
        assert_eq!(stopped.end, Ending::Stopped);
        for code in [1, 0x4001_0004, 255] {
            assert_eq!(
                SessionEnd::resolve(Some(code), "", None, None).end,
                Ending::Unknown
            );
        }
        assert_eq!(SessionEnd::resolve(Some(0), "", None, None).end, Ending::Quit);
    }

    const NO_MEMORY: &str = "2026-12-25 23:21:17.659 [21104] [crash] Ne heap error 0x58 (fatal) on thread 21104: FATAL \
                             ERROR : allocateAligned / useAddressSpace(block = 0x34023070, allocSize = 14680080) \
                             failed.Out of physical memory or Virtual memory problem; heap 000001FE04E35B70 'SAVE_TEMP', \
                             capacity 52428800, used 143472\n";
    const WRITER: &str = "2026-12-25 23:21:17.935 [18808] [crash] unhandled exception (0x20474343) at \
                          KERNELBASE.dll+0xc56ca reached the top-level filter; passing it to the game's filter\n";
    const ABORT: &str = "2026-12-25 23:21:27.252 [21104] [crash] unhandled ACCESS_VIOLATION (0xc0000005) at \
                         F1_25.exe+0x391a834 reached the top-level filter; passing it to the game's filter\n";
    const RAN_OUT: &str =
        "Windows had no 14 MB left to give F1 25 for its memory heap SAVE_TEMP (heap error 0x58); ";

    #[test]
    fn a_heap_error_before_the_exception_is_the_first_cause() {
        let end = resolve(&format!("{ATTACHED}{NO_MEMORY}{WRITER}{ABORT}{DIED}"));
        assert_eq!((end.end, end.crash_code), (Ending::Crash, Some(0xc000_0005)));
        assert_eq!(
            end.reason,
            format!(
                "{RAN_OUT}the mod loader saw an unhandled exception (access violation, 0xc0000005), then F1 25 exited \
                 with code -1073741819"
            )
        );
        let unread = SessionEnd::resolve(
            None,
            "the EA app started F1 25",
            None,
            Some(&seen(&format!("{ATTACHED}{NO_MEMORY}{WRITER}"))),
        );
        assert_eq!(
            (unread.end, unread.crash_code),
            (Ending::Crash, Some(0x2047_4343))
        );
        assert!(unread.reason.starts_with(RAN_OUT), "{}", unread.reason);
        let died = resolve(&format!("{ATTACHED}{NO_MEMORY}{DIED}"));
        assert_eq!((died.end, died.crash_code), (Ending::Crash, Some(0xc000_0005)));
        assert!(died.reason.starts_with(RAN_OUT), "{}", died.reason);
    }

    #[test]
    fn a_heap_error_that_is_not_the_first_cause_is_not_named() {
        for log in [
            format!("{ATTACHED}{WRITER}{NO_MEMORY}{ABORT}{DIED}"),
            format!("{ATTACHED}{NO_MEMORY}{ATTACHED}{WRITER}{DIED}"),
            format!(
                "{ATTACHED}{}{WRITER}{DIED}",
                NO_MEMORY.replace("(fatal)", "(not fatal)")
            ),
        ] {
            let end = resolve(&log);
            assert_eq!(
                (end.end, end.crash_code),
                (Ending::Crash, Some(0x2047_4343)),
                "{log}"
            );
            assert!(end.reason.starts_with("the mod loader saw"), "{}", end.reason);
        }
        let quit = SessionEnd::resolve(Some(0), "", None, Some(&seen(&format!("{ATTACHED}{NO_MEMORY}"))));
        assert_eq!(quit.end, Ending::Quit);
    }

    const READING: &str = "2026-12-26 02:33:28.770 [36104] [perf] last 60 s: memory: RAM 26442/32648 MiB used, commit \
                           54391/57024 MiB used; game working set 6461 MiB\n";
    const REFUSED: &str = "2026-12-26 02:33:44.519 [39984] [render] graphics heap failure 1: CreateHeap of 128.0 MiB \
                           returned 0x8007000e, 0.5 s ago\n";
    const STALLED: &str = "2026-12-26 02:33:59.519 [39984] [stall] end of load-stall report 1\n";
    const CLOSED_BY_WINDOWS: &str = "02:34:03.464 [stub] [offline] game exited with code 3489660927\n";

    #[test]
    fn a_freeze_without_memory_left_names_the_memory() {
        let end = resolve(&format!(
            "{ATTACHED}{READING}{REFUSED}{STALLED}{CLOSED_BY_WINDOWS}"
        ));
        assert_eq!((end.end, end.crash_code), (Ending::Crash, Some(0xcfff_ffff)));
        assert_eq!(
            end.reason,
            "F1 25 couldn't get 128.0 MiB for its graphics (0x8007000e) 15 s before its log ended, and Windows had 95% of \
             its memory limit in use at the last check; F1 25 was closed while it wasn't responding (0xcfffffff)"
        );
        for log in [
            format!("{ATTACHED}{STALLED}{CLOSED_BY_WINDOWS}"),
            format!("{ATTACHED}{READING}{REFUSED}{ATTACHED}{STALLED}{CLOSED_BY_WINDOWS}"),
        ] {
            assert_eq!(
                resolve(&log).reason,
                "F1 25 was closed while it wasn't responding (0xcfffffff)",
                "{log}"
            );
        }
    }

    #[test]
    fn a_game_closed_while_not_responding_is_a_crash_of_its_own_kind() {
        let record = |end: Option<SessionEnd>, exit_code: Option<i32>| SessionRecord {
            dir: std::path::PathBuf::new(),
            request_id: None,
            started: Some(1.0),
            ended: Some(2.0),
            exit_code,
            end,
            gpu_memory: None,
        };
        let hung = resolve(&format!("{ATTACHED}{CLOSED_BY_WINDOWS}"));
        assert_eq!(hung.exit_code, Some(NOT_RESPONDING as i32));
        let hung = record(Some(hung), None);
        assert!(hung.crashed() && hung.not_responding());
        assert!(record(None, Some(NOT_RESPONDING as i32)).not_responding());
        let faulted = resolve(&format!("{ATTACHED}{UNHANDLED}{CLOSED_BY_WINDOWS}"));
        let faulted = record(Some(faulted), Some(NOT_RESPONDING as i32));
        assert!(
            faulted.crashed() && !faulted.not_responding(),
            "an exception came first"
        );
        assert!(!record(None, Some(0xc000_0005_u32 as i32)).not_responding());
        let stopped = SessionEnd::resolve(Some(NOT_RESPONDING as i32), "", Some("the launcher"), None);
        assert!(
            !record(Some(stopped), None).not_responding(),
            "a stop is no crash"
        );
    }

    #[test]
    fn a_heap_error_is_named_before_the_last_memory_reading() {
        let end = resolve(&format!("{ATTACHED}{READING}{NO_MEMORY}{DIED}"));
        assert!(end.reason.starts_with(RAN_OUT), "{}", end.reason);
        assert!(!end.reason.contains("memory limit"), "{}", end.reason);
        let quit = SessionEnd::resolve(
            Some(0),
            "",
            None,
            Some(&seen(&format!("{ATTACHED}{READING}{REFUSED}"))),
        );
        assert_eq!(quit.reason, "F1 25 exited with code 0");
    }

    #[test]
    fn an_exit_that_ends_a_close_is_a_quit() {
        const CLOSE: &str = "[crash] TerminateProcess(4294967295) ends a close the game was asked for (WM_CLOSE 5.2 s \
                             earlier); no crash report\n";
        let log = format!("{ATTACHED}{CLOSE}[stub] [offline] game exited with code 4294967295\n");
        let end = SessionEnd::resolve(Some(-1), "", None, Some(&seen(&log)));
        assert_eq!(
            (end.end, end.exit_code, end.crash_code),
            (Ending::Quit, Some(-1), None)
        );
        assert_eq!(
            end.reason,
            "F1 25 was closed and exited with code -1 on the way out"
        );
        let end = SessionEnd::resolve(
            None,
            "the EA app started F1 25",
            None,
            Some(&seen(&format!("{ATTACHED}{CLOSE}"))),
        );
        assert_eq!((end.end, end.exit_code), (Ending::Quit, None));

        let crashed = format!("{ATTACHED}{UNHANDLED}{CLOSE}");
        let end = SessionEnd::resolve(Some(-1), "", None, Some(&seen(&crashed)));
        assert_eq!((end.end, end.crash_code), (Ending::Crash, Some(0xc000_0005)));
        let end = SessionEnd::resolve(
            Some(-1073741819),
            "",
            None,
            Some(&seen(&log.replace("4294967295", "3221225477"))),
        );
        assert_eq!((end.end, end.crash_code), (Ending::Crash, Some(0xc000_0005)));

        let earlier = format!("{ATTACHED}{CLOSE}{ATTACHED}");
        let end = SessionEnd::resolve(Some(-1), "", None, Some(&seen(&earlier)));
        assert_eq!(end.end, Ending::Unknown);
    }

    const ASKED: &str = "2026-12-22 22:26:52.263 [ 3076] [crash] the game's window got WM_CLOSE; an exit within 60 s is \
                         that close, with no crash report\n";
    const FAULT: &str = "2026-12-22 22:27:06.808 [12692] [crash] #1 first-chance (the game may still handle it) \
                         ACCESS_VIOLATION (0xc0000005) on thread 12692, 268 s after load, at sl.common.dll+0x30729\n";
    const TOP_LEVEL: &str = "2026-12-22 22:27:06.809 [12692] [crash] unhandled ACCESS_VIOLATION (0xc0000005) at \
                             sl.common.dll+0x30729 reached the top-level filter; passing it to the game's filter\n";
    const DIED: &str = "22:27:19.572 [stub] [offline] game exited with code 3221225477\n";

    fn resolve(log: &str) -> SessionEnd {
        SessionEnd::resolve(Some(-1), "", None, Some(&seen(log)))
    }

    #[test]
    fn a_fault_after_the_close_was_asked_for_is_not_a_crash() {
        let end = resolve(&format!("{ATTACHED}{ASKED}{FAULT}{DIED}"));
        assert_eq!(
            end,
            SessionEnd {
                end: Ending::ClosedFault,
                exit_code: Some(-1073741819),
                crash_code: Some(0xc000_0005),
                fault: Some("sl.common.dll+0x30729".into()),
                reason: "F1 25 was closed and faulted on the way out at sl.common.dll+0x30729; it exited with code \
                         -1073741819"
                    .into(),
            }
        );
        let caught = format!("{ATTACHED}{ASKED}{FAULT}{TOP_LEVEL}");
        assert_eq!(resolve(&caught).end, Ending::ClosedFault);
        let unread = SessionEnd::resolve(None, "the EA app started F1 25", None, Some(&seen(&caught)));
        assert_eq!(
            (unread.end, unread.exit_code, unread.fault.as_deref()),
            (Ending::ClosedFault, None, Some("sl.common.dll+0x30729"))
        );
        let clean = format!("{ATTACHED}{ASKED}{FAULT}[stub] [offline] game exited with code 0\n");
        assert_eq!(resolve(&clean).end, Ending::Quit);
    }

    #[test]
    fn a_fault_before_the_close_stays_a_crash() {
        let before = FAULT.replace("22:27:06.808", "22:26:50.000");
        for log in [
            format!("{ATTACHED}{before}{ASKED}{DIED}"),
            format!("{ATTACHED}{before}{ASKED}{FAULT}{DIED}"),
            format!("{ATTACHED}{FAULT}{DIED}"),
        ] {
            let end = resolve(&log);
            assert_eq!((end.end, end.fault), (Ending::Crash, None), "{log}");
        }
    }

    #[test]
    fn a_frozen_game_the_player_closed_stays_a_crash() {
        let stall = "2026-12-22 22:26:40.100 [21244] [stall] load-stall report 1 of at most 3: the running session has \
                     had no frame for 6.0 s; 90 thread(s) read in 12 ms; written to swofty/stall-1.txt\n";
        let end = resolve(&format!("{ATTACHED}{stall}{ASKED}{FAULT}{DIED}"));
        assert_eq!((end.end, end.fault), (Ending::Crash, None));
        let ended_by_windows = DIED.replace("3221225477", "3489660927");
        let end = resolve(&format!("{ATTACHED}{ASKED}{ended_by_windows}"));
        assert_eq!((end.end, end.crash_code), (Ending::Crash, Some(0xcfff_ffff)));
    }

    #[test]
    fn a_hang_the_game_came_back_from_leaves_the_end_as_it_was() {
        let hang = "2026-12-22 20:40:00.100 [21244] [stall] load-stall report 1 of at most 3: the session froze: the game \
                    has drawn no frame for 6.4 s, 37.3 s after the session started running; 90 thread(s) read in 12 ms; \
                    written to swofty/stall-1.txt\n";
        let raced_on = "2026-12-22 20:41:30.000 [ 3564] [perf] last 60 s: 3451 frame(s) (58 fps, p99 23.6 ms, 0 over 50 \
                        ms); swofty 19.451 ms/s on game threads; worst call 1.00 ms\n";
        assert_eq!(
            resolve(&format!("{ATTACHED}{hang}{raced_on}{ASKED}{FAULT}{DIED}")).end,
            Ending::ClosedFault
        );
        let hung = resolve(&format!("{ATTACHED}{hang}{DIED}"));
        assert_eq!((hung.end, hung.crash_code), (Ending::Crash, Some(0xc000_0005)));
        let crashed = resolve(&format!("{ATTACHED}{hang}{raced_on}{FAULT}{DIED}"));
        assert_eq!((crashed.end, crashed.fault), (Ending::Crash, None));
    }

    #[test]
    fn a_fault_in_an_earlier_process_or_long_after_the_close_stays_a_crash() {
        let late = FAULT.replace("22:27:06.808", "22:28:06.808");
        assert_eq!(
            resolve(&format!("{ATTACHED}{ASKED}{late}{DIED}")).end,
            Ending::Crash
        );
        let restarted = format!("{ATTACHED}{ASKED}{ATTACHED}{FAULT}{DIED}");
        assert_eq!(resolve(&restarted).end, Ending::Crash);
    }

    #[test]
    fn an_early_report_alone_is_not_a_crash() {
        let early = "[crash] #1 first-chance (the game may still handle it) ACCESS_VIOLATION (0xc0000005) on thread 6276\n\
                     [crash] early report swofty\\jump-20261227-123300.txt: a jump to 0x0, where there is no code; the \
                     fault is passed on and the game may go on\n\
                     [crash] ExitProcess(0) on thread 6276, 52 s after load\n";
        let end = resolve(&format!("{ATTACHED}{early}"));
        assert_ne!(end.end, Ending::Crash, "{}", end.reason);
    }

    #[test]
    fn a_confirmed_fatal_exit_with_code_zero_is_a_crash() {
        let first_chance = "[crash] #1 first-chance ACCESS_VIOLATION (0xc0000005) on thread 6276\n";
        let termination = "[crash] TerminateProcess(0) on thread 6276, 52 s after load\n";
        let report = "[crash] writing a crash report: TerminateProcess(0 = 0x0) on thread 6276, 0.0 s after a fatal-class exception\n";
        let stub = "[stub] [offline] game exited with code 0\n";
        let log = format!("{ATTACHED}{first_chance}{termination}{report}{stub}");
        let seen = seen(&log);
        for stopped in [None, Some("Stop in the launcher closed F1 25")] {
            let end = SessionEnd::resolve(Some(0), "", stopped, Some(&seen));
            assert_eq!((end.end, end.exit_code), (Ending::Crash, Some(0)));
        }
        assert!(
            crate::diagnostics::launch::classify(0, std::time::Duration::ZERO, Some(&seen), Vec::new)
                .is_none()
        );

        let recovered = format!("{ATTACHED}{first_chance}{termination}{stub}");
        let end = SessionEnd::resolve(Some(0), "", None, Some(&LoaderSeen::scan(&recovered)));
        assert_eq!((end.end, end.exit_code), (Ending::Quit, Some(0)));
    }

    #[test]
    fn a_load_the_core_stopped_is_named() {
        let end = SessionEnd::resolve(Some(CORE_STOPPED_LOAD), "", None, Some(&seen(ATTACHED)));
        assert_eq!(end.end, Ending::Stopped);
        assert!(
            end.reason.contains("the core closed F1 25 at the session load"),
            "{}",
            end.reason
        );
        let plain = SessionEnd::resolve(Some(CORE_STOPPED_LOAD), "", None, None);
        assert_eq!(plain.end, Ending::Unknown);
    }

    #[test]
    fn the_session_launchers_line_gives_the_code_the_session_could_not_read() {
        let ea = "[stub] [offline] game exited with code 1\n";
        let end = SessionEnd::resolve(None, "the EA app started F1 25", None, Some(&seen(ea)));
        assert_eq!((end.end, end.exit_code), (Ending::Unknown, Some(1)));
        let proton = "[stub] [offline] game exited with code 3221225477\n";
        let end = SessionEnd::resolve(Some(5), "", None, Some(&seen(proton)));
        assert_eq!((end.end, end.exit_code), (Ending::Crash, Some(-1073741819)));
        let end = SessionEnd::resolve(None, "the EA app started F1 25", None, Some(&seen(ATTACHED)));
        assert_eq!(
            end,
            SessionEnd {
                end: Ending::Unknown,
                exit_code: None,
                crash_code: None,
                fault: None,
                reason: "the EA app started F1 25".into(),
            }
        );
    }

    #[test]
    fn an_unhandled_exception_is_a_crash_when_the_ea_app_started_the_game() {
        let log = format!("{ATTACHED}{UNHANDLED}");
        let end = SessionEnd::resolve(None, "the EA app started F1 25", None, Some(&seen(&log)));
        assert_eq!(
            (end.end, end.exit_code, end.crash_code),
            (Ending::Crash, None, Some(0xc000_0005))
        );
        assert!(end.reason.contains("access violation"), "{}", end.reason);
        let stopped = SessionEnd::resolve(
            None,
            "",
            Some("Stop in the launcher closed F1 25"),
            Some(&seen(&log)),
        );
        assert_eq!(stopped.end, Ending::Stopped);
    }

    #[test]
    fn a_stop_is_not_a_crash() {
        let crashed = format!("{ATTACHED}{UNHANDLED}");
        let end = SessionEnd::resolve(
            Some(-1),
            "",
            Some("Stop in the launcher closed F1 25"),
            Some(&seen(&crashed)),
        );
        assert_eq!(
            (end.end, end.exit_code, end.crash_code),
            (Ending::Stopped, Some(-1), None)
        );
        assert_eq!(
            end.reason,
            "Stop in the launcher closed F1 25; F1 25 exited with code -1"
        );
        let end = SessionEnd::resolve(None, "signal 9", Some("asked to stop"), None);
        assert_eq!((end.end, end.exit_code), (Ending::Stopped, None));
        assert_eq!(end.reason, "asked to stop; signal 9");
    }

    #[test]
    fn the_end_file_decides_what_shows_as_a_crash() {
        let root = std::env::temp_dir().join(format!("swofty-session-end-{}", std::process::id()));
        let dir = root.join("sessions/20261023-221530");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(root.join("sessions/latest.txt"), format!("{}\n", dir.display())).unwrap();
        std::fs::write(dir.join("game_start"), "100\n").unwrap();
        request_stop(&root);
        assert!(dir.join(STOP_FILE).is_file());
        std::fs::write(dir.join("exit_code"), "-1\n").unwrap();
        std::fs::write(dir.join("game_end"), "200\n").unwrap();
        assert!(
            !SessionRecord::read(&dir).crashed(),
            "no end file: -1 is not a crash code"
        );
        let mut end = SessionEnd::resolve(Some(-1), "", Some("Stop in the launcher closed F1 25"), None);
        end.write(&dir).unwrap();
        let record = SessionRecord::read(&dir);
        assert_eq!(record.end.as_ref(), Some(&end));
        assert!(!record.crashed());
        for (ending, code, shown) in [
            (Ending::Crash, Some(-1), true),
            (Ending::Unknown, Some(-1), false),
            (Ending::Unknown, None, false),
            (Ending::Quit, Some(0), false),
            (Ending::ClosedFault, Some(-1073741819), false),
        ] {
            end.end = ending;
            end.exit_code = code;
            end.write(&dir).unwrap();
            assert_eq!(SessionRecord::read(&dir).crashed(), shown, "{ending:?} {code:?}");
        }
        std::fs::remove_file(dir.join(STOP_FILE)).unwrap();
        request_stop(&root);
        assert!(!dir.join(STOP_FILE).exists(), "the session has ended");
        std::fs::remove_dir_all(&root).ok();
    }
}
