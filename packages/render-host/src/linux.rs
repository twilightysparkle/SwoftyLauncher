//! The Linux render host: WebKitGTK in a GTK offscreen window. The window is shown, so the page is not throttled,
//! but it is never on a screen. WebKitGTK gives the scheme no request bodies without webkit2gtk 2.40, so
//! `render.js` sends through the webview's IPC here, and the answers go back by script.

use std::cell::RefCell;
use std::io::Write;
use std::os::fd::FromRawFd;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gtk::glib;
use gtk::prelude::*;
use webkit2gtk::{HardwareAccelerationPolicy, SecurityManagerExt, SettingsExt, WebContextExt, WebViewExt};
use wry::{
    NewWindowResponse, PermissionResponse, ProxyConfig, ProxyEndpoint, WebViewBuilder, WebViewBuilderExtUnix,
    WebViewExtUnix,
};

use crate::{HEIGHT, WIDTH, ack_script, emit, ipc, respond};
use swofty_render::protocol::{FromHost, Start};
use swofty_render::route::{self, Router};
use swofty_render::{Paths, SCHEME};

/// IPC answers waiting to go back to the page.
type Acks = Rc<RefCell<Vec<(u64, Result<(), String>)>>>;

/// Set before any thread starts.
pub fn prepare() {
    // SAFETY: no other thread exists yet.
    unsafe {
        if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
            std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
        }
        // Device pixel ratio 1, so the page's canvas is 1920x1080.
        std::env::set_var("GDK_SCALE", "1");
        std::env::set_var("GDK_DPI_SCALE", "1");
    }
}

/// The protocol goes to a copy of stdout that child processes don't inherit; stdout itself then points at
/// stderr, so nothing GTK or WebKit prints can break the protocol.
pub fn protocol_out() -> Box<dyn Write + Send> {
    // SAFETY: plain fd calls on this process's own standard descriptors.
    unsafe {
        let fd = libc::fcntl(1, libc::F_DUPFD_CLOEXEC, 3);
        if fd < 0 {
            return Box::new(std::io::stdout());
        }
        libc::dup2(2, 1);
        Box::new(std::fs::File::from_raw_fd(fd))
    }
}

pub fn die(code: i32) -> ! {
    // SAFETY: plain syscalls. The service starts this process as the leader of its own process group, which holds
    // the WebKit processes too; only then is the whole group killed.
    unsafe {
        if libc::getpgrp() == libc::getpid() {
            libc::kill(0, libc::SIGKILL);
        }
        libc::_exit(code)
    }
}

/// The service's process: this process's parent.
pub struct Parent(libc::pid_t);

impl Parent {
    pub fn open(pid: u32) -> Option<Self> {
        let pid = libc::pid_t::try_from(pid).ok()?;
        let parent = Self(pid);
        parent.alive().then_some(parent)
    }

    pub fn alive(&self) -> bool {
        // SAFETY: a plain syscall.
        unsafe { libc::getppid() == self.0 }
    }
}

pub fn run(start: Start, _paths: Option<Paths>) -> i32 {
    if let Err(e) = gtk::init() {
        emit(
            &FromHost::Unavailable {
                why: format!("GTK didn't start: {e}"),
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
    let window = gtk::OffscreenWindow::new();
    window.set_default_size(WIDTH as i32, HEIGHT as i32);
    let acks: Acks = Rc::default();
    let ipc_router = router.clone();
    let ipc_acks = acks.clone();
    // Incognito: an ephemeral WebKit context with no storage kept between jobs. The proxy (a dead address, with
    // no exceptions, loopback included) keeps the page off the network; the custom scheme is not proxied.
    let built = WebViewBuilder::new()
        .with_incognito(true)
        .with_proxy_config(ProxyConfig::Http(ProxyEndpoint {
            host: "127.0.0.1".into(),
            port: "9".into(),
        }))
        .with_devtools(false)
        .with_hotkeys_zoom(false)
        .with_focused(false)
        .with_clipboard(false)
        .with_autoplay(false)
        .with_back_forward_navigation_gestures(false)
        .with_initialization_script_for_main_only(route::IPC_FLAG, true)
        .with_ipc_handler(move |request| {
            // Only the page's own origin can run script here: navigation anywhere else is denied, and the CSP
            // keeps frames to the same origin. The router checks every message as it checks a POST.
            if let Some(ack) = ipc(&ipc_router, request.body()) {
                ipc_acks.borrow_mut().push(ack);
            }
        })
        .with_custom_protocol(SCHEME.into(), move |_, request| respond(&router, request))
        .with_navigation_handler(|url| route::allowed_url(&url))
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_download_started_handler(|_, _| false)
        .with_permission_handler(|_| PermissionResponse::Deny)
        .build_gtk(&window);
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
    let view = webview.webview();
    if let Some(settings) = WebViewExt::settings(&view) {
        settings.set_enable_webgl(true);
        settings.set_hardware_acceleration_policy(HardwareAccelerationPolicy::Always);
        settings.set_enable_webrtc(false);
        settings.set_enable_media(false);
        settings.set_enable_media_stream(false);
        settings.set_enable_dns_prefetching(false);
        settings.set_enable_hyperlink_auditing(false);
        settings.set_enable_developer_extras(false);
        settings.set_enable_write_console_messages_to_stdout(false);
    }
    view.set_is_muted(true);
    view.set_size_request(WIDTH as i32, HEIGHT as i32);
    // `fetch` to a custom scheme needs it registered for CORS; wry only registers it as secure.
    if let Some(security) = WebViewExt::context(&view).and_then(|c| c.security_manager()) {
        security.register_uri_scheme_as_cors_enabled(SCHEME);
    }
    // No alert, confirm or prompt box: handling the dialog without answering it dismisses it at once (confirm gives
    // false, prompt null).
    view.connect_script_dialog(|_, _| true);
    view.connect_web_process_terminated(|_, reason| {
        emit(
            &FromHost::Crashed {
                why: format!("the WebKit web process ended ({reason:?})"),
            },
            &[],
        );
        crate::die(1);
    });
    window.show_all();
    if let Err(e) = webview.load_url(&route::page_url(&start.page)) {
        emit(
            &FromHost::Crashed {
                why: format!("the page didn't load: {e}"),
            },
            &[],
        );
        return 1;
    }
    glib::timeout_add_local(Duration::from_millis(4), move || {
        let answers: Vec<_> = acks.borrow_mut().drain(..).collect();
        for (id, answer) in answers {
            let _ = webview.evaluate_script(&ack_script(id, &answer));
        }
        glib::ControlFlow::Continue
    });
    gtk::main();
    0
}
