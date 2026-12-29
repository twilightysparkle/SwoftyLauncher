//! The render process alone, as `swofty-launcher.exe render-host` runs it: a test that started the launcher itself
//! would have it compiled a second time in every test build.

fn main() {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    if args
        .first()
        .is_none_or(|a| a != swofty_render::process::HOST_MODE)
    {
        std::process::exit(2);
    }
    std::process::exit(swofty_render_host::main(&args[1..]));
}
