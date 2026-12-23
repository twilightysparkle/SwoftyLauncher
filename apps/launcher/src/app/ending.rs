//! The computer or its session ends while the launcher is open: the launcher is told, so it can close as if the player
//! had closed it.

use std::sync::atomic::{AtomicBool, Ordering};

static ENDS: AtomicBool = AtomicBool::new(false);

/// Whether the system asked this program to end.
pub(crate) fn asked() -> bool {
    ENDS.load(Ordering::Relaxed)
}

/// Listens from now on for the system asking this program to end. On Windows the system then waits for a few seconds
/// before it ends the program itself.
pub(crate) fn listen() {
    #[cfg(target_os = "linux")]
    linux::listen();
    #[cfg(windows)]
    windows::listen();
}

#[cfg(target_os = "linux")]
mod linux {
    use super::{ENDS, Ordering};

    extern "C" fn ends(_: libc::c_int) {
        ENDS.store(true, Ordering::Relaxed);
    }

    pub(super) fn listen() {
        // SAFETY: the handler only stores to an atomic, which a signal handler may do.
        unsafe {
            libc::signal(
                libc::SIGTERM,
                ends as extern "C" fn(libc::c_int) as libc::sighandler_t,
            );
        }
    }
}

#[cfg(windows)]
mod windows {
    use std::time::Duration;

    use ::windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use ::windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use ::windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, MSG, RegisterClassW, WINDOW_EX_STYLE,
        WINDOW_STYLE, WM_ENDSESSION, WNDCLASSW,
    };
    use ::windows::core::w;

    use super::{ENDS, Ordering};

    /// Windows ends a program that takes longer than five seconds.
    const HOLD: Duration = Duration::from_millis(4500);

    unsafe extern "system" fn heard(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        if message == WM_ENDSESSION && w.0 != 0 {
            ENDS.store(true, Ordering::Relaxed);
            // The program may be ended as soon as this returns, and it ends by itself before that when it is done.
            std::thread::sleep(HOLD);
            return LRESULT(0);
        }
        // SAFETY: the arguments are the ones Windows gave.
        unsafe { DefWindowProcW(window, message, w, l) }
    }

    /// Only a top-level window is told. This one is never shown.
    pub(super) fn listen() {
        let listening = std::thread::Builder::new().name("system-end".into());
        listening
            .spawn(|| {
                // SAFETY: the class and the window belong to this thread, which reads their messages until it ends.
                unsafe {
                    let Ok(module) = GetModuleHandleW(None) else {
                        return;
                    };
                    let class = WNDCLASSW {
                        lpfnWndProc: Some(heard),
                        hInstance: module.into(),
                        lpszClassName: w!("SwoftyLauncherEnd"),
                        ..Default::default()
                    };
                    if RegisterClassW(&class) == 0 {
                        return;
                    }
                    let made = CreateWindowExW(
                        WINDOW_EX_STYLE(0),
                        w!("SwoftyLauncherEnd"),
                        w!("Swofty Launcher"),
                        WINDOW_STYLE(0),
                        0,
                        0,
                        0,
                        0,
                        None,
                        None,
                        Some(module.into()),
                        None,
                    );
                    if made.is_err() {
                        return;
                    }
                    let mut message = MSG::default();
                    while GetMessageW(&mut message, None, 0, 0).as_bool() {
                        DispatchMessageW(&message);
                    }
                }
            })
            .ok();
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    #[test]
    fn a_request_to_end_is_heard_and_does_not_end_the_program() {
        super::listen();
        assert!(!super::asked());
        // SAFETY: the signal goes to this process, which handles it.
        unsafe { libc::raise(libc::SIGTERM) };
        assert!(super::asked());
    }
}
