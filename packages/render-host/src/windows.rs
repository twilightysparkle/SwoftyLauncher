//! The Windows render host: WebView2 under a popup window that is never shown. The webview's controller stays
//! visible, so the page is not throttled (a hidden controller renders at 1 fps), and nothing reaches the screen.

use std::io::Write;
use std::num::NonZeroIsize;
use std::sync::Arc;

use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_PROCESS_FAILED_KIND, ICoreWebView2Controller3,
};
use webview2_com::{ProcessFailedEventHandler, ScriptDialogOpeningEventHandler};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WAIT_OBJECT_0, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, PROCESS_SYNCHRONIZE, TerminateProcess, WaitForSingleObject,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, MSG, RegisterClassW, TranslateMessage,
    WINDOW_EX_STYLE, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows_core::{Interface, w};
use wry::dpi::{PhysicalPosition, PhysicalSize};
use wry::raw_window_handle::{HandleError, HasWindowHandle, Win32WindowHandle, WindowHandle};
use wry::{
    NewWindowResponse, PermissionResponse, Rect, WebContext, WebViewBuilder, WebViewBuilderExtWindows,
    WebViewExtWindows,
};

use crate::{HEIGHT, WIDTH, emit, respond};
use swofty_render::protocol::{FromHost, Start};
use swofty_render::route::{self, Router};
use swofty_render::{Paths, SCHEME};

/// Replaces wry's default browser arguments (keeping its `--disable-features` list): a proxy at a dead address
/// for every host including loopback, so nothing on the network or this PC is reachable (the custom scheme is
/// not proxied); WebRTC kept to the dead proxy; no DNS prefetch; no sound.
pub const BROWSER_ARGS: &str = "--disable-features=WebRtcHideLocalIpsWithMdns,msWebOOUI,msPdfOOUI,msSmartScreenProtection \
     --proxy-server=http://127.0.0.1:9 --proxy-bypass-list=<-loopback> \
     --force-webrtc-ip-handling-policy=disable_non_proxied_udp --dns-prefetch-disable --mute-audio";

pub fn prepare() {}

pub fn protocol_out() -> Box<dyn Write + Send> {
    Box::new(std::io::stdout())
}

pub fn die(code: i32) -> ! {
    // SAFETY: ends this process at once; the WebView2 processes follow it, and the service's job object holds
    // them in any case.
    unsafe {
        let _ = TerminateProcess(GetCurrentProcess(), code as u32);
    }
    std::process::abort()
}

/// The service's process, watched through a handle opened at start.
pub struct Parent(isize);

impl Parent {
    pub fn open(pid: u32) -> Option<Self> {
        // SAFETY: a plain Win32 call; the handle is kept for the process's life.
        let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) }.ok()?;
        Some(Self(handle.0 as isize))
    }

    pub fn alive(&self) -> bool {
        let handle = windows::Win32::Foundation::HANDLE(self.0 as *mut core::ffi::c_void);
        // SAFETY: the handle stays open.
        unsafe { WaitForSingleObject(handle, 0) != WAIT_OBJECT_0 }
    }
}

struct Popup(HWND);

impl HasWindowHandle for Popup {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let raw = NonZeroIsize::new(self.0.0 as isize).ok_or(HandleError::Unavailable)?;
        // SAFETY: the window lives until the process ends.
        Ok(unsafe { WindowHandle::borrow_raw(Win32WindowHandle::new(raw).into()) })
    }
}

unsafe extern "system" fn window_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: the default handling of a message for our own window.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

/// A 1920x1080 popup window that is never shown and never takes focus.
fn popup() -> Option<HWND> {
    // SAFETY: plain Win32 calls with valid arguments.
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None).map(Into::into).unwrap_or_default();
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: w!("SwoftyRenderHost"),
            ..Default::default()
        };
        RegisterClassW(&class);
        CreateWindowExW(
            WINDOW_EX_STYLE(WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0),
            w!("SwoftyRenderHost"),
            w!("Swofty render"),
            WS_POPUP,
            0,
            0,
            WIDTH as i32,
            HEIGHT as i32,
            None,
            None,
            Some(instance),
            None,
        )
        .ok()
    }
}

pub fn run(start: Start, paths: Option<Paths>) -> i32 {
    if let Err(e) = wry::webview_version() {
        emit(
            &FromHost::Unavailable {
                why: format!("no WebView2 runtime ({e})"),
            },
            &[],
        );
        return 0;
    }
    let router = match Router::new(&start.root, &start.input, start.start) {
        Ok(router) => Arc::new(router),
        Err(e) => {
            emit(
                &FromHost::Error {
                    text: format!("the add-on's folder can't be read: {e}"),
                },
                &[],
            );
            return 0;
        }
    };
    let Some(hwnd) = popup() else {
        emit(
            &FromHost::Unavailable {
                why: "no window for the webview".into(),
            },
            &[],
        );
        return 0;
    };
    let mut context = WebContext::new(paths.map(|p| p.webview()));
    let built = WebViewBuilder::new_with_web_context(&mut context)
        .with_bounds(Rect {
            position: PhysicalPosition::new(0, 0).into(),
            size: PhysicalSize::new(WIDTH, HEIGHT).into(),
        })
        .with_visible(true)
        .with_incognito(true)
        .with_devtools(false)
        .with_hotkeys_zoom(false)
        .with_focused(false)
        .with_clipboard(false)
        .with_autoplay(false)
        .with_back_forward_navigation_gestures(false)
        .with_general_autofill_enabled(false)
        .with_additional_browser_args(BROWSER_ARGS)
        .with_browser_accelerator_keys(false)
        .with_default_context_menus(false)
        .with_custom_protocol(SCHEME.into(), move |_, request| respond(&router, request))
        .with_navigation_handler(|url| route::allowed_url(&url))
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_download_started_handler(|_, _| false)
        .with_permission_handler(|_| PermissionResponse::Deny)
        .build_as_child(&Popup(hwnd));
    let webview = match built {
        Ok(webview) => webview,
        // This PC can't make the webview: no job would fare better.
        Err(e) => {
            emit(
                &FromHost::Unavailable {
                    why: format!("the webview didn't start: {e}"),
                },
                &[],
            );
            return 0;
        }
    };
    // SAFETY: COM calls on the controller and webview wry made, on their thread.
    unsafe {
        if let Ok(controller) = webview.controller().cast::<ICoreWebView2Controller3>() {
            // Device pixel ratio 1 whatever the display's scaling, so the page's canvas is 1920x1080.
            let _ = controller.SetShouldDetectMonitorScaleChanges(false);
            let _ = controller.SetRasterizationScale(1.0);
        }
        let failed = ProcessFailedEventHandler::create(Box::new(|_, args| {
            let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
            if let Some(args) = args {
                args.ProcessFailedKind(&mut kind)?;
            }
            // Browser, page, page unresponsive, frame and GPU process failures end the render; the job is tried
            // again from its first missing frame. Utility process failures don't touch the page.
            if matches!(kind.0, 0..=3 | 6) {
                emit(
                    &FromHost::Crashed {
                        why: format!("a WebView2 process failed (kind {})", kind.0),
                    },
                    &[],
                );
                crate::die(1);
            }
            Ok(())
        }));
        let mut token = 0i64;
        let _ = webview.webview().add_ProcessFailed(&failed, &mut token);
        // No alert, confirm or prompt box: with the default dialogs off, a dialog no handler accepts is
        // dismissed at once (confirm gives false, prompt null).
        if let Ok(settings) = webview.webview().Settings() {
            let _ = settings.SetAreDefaultScriptDialogsEnabled(false);
        }
        let dialogs = ScriptDialogOpeningEventHandler::create(Box::new(|_, _| Ok(())));
        let mut token = 0i64;
        let _ = webview.webview().add_ScriptDialogOpening(&dialogs, &mut token);
    }
    if let Err(e) = webview.load_url(&route::page_url(&start.page)) {
        emit(
            &FromHost::Crashed {
                why: format!("the page didn't load: {e}"),
            },
            &[],
        );
        return 1;
    }
    let mut msg = MSG::default();
    // SAFETY: the standard message loop of this thread.
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    drop(webview);
    0
}
