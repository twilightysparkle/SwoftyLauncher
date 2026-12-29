//! `swofty-ads --parent <x11 window> --data <dir>`: hosts the launcher's ad
//! slots on Linux as child windows of the launcher's X11 window. It reads
//! `swofty_ads::Command` lines on stdin and quits when stdin closes.
//!
//! `swofty-ads render --data <dir>`: the render service's webview process
//! (`swofty_render_host`), which `swofty run` starts while the game runs.

#[cfg(target_os = "linux")]
mod linux;

fn main() {
    #[cfg(target_os = "linux")]
    {
        let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
        if args.first().is_some_and(|a| a == "render") {
            std::process::exit(swofty_render_host::main(&args[1..]));
        }
    }
    #[cfg(target_os = "linux")]
    std::process::exit(linux::run());
    #[cfg(not(target_os = "linux"))]
    {
        eprintln!("swofty-ads only runs on Linux");
        std::process::exit(2);
    }
}
