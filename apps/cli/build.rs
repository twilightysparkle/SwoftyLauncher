// Windows gives the main thread a 1 MiB stack; the swofty command's clap tree needs more in debug builds, so the
// binary asks for the 8 MiB Linux gives.
const STACK: u32 = 8 * 1024 * 1024;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    match (os.as_str(), env.as_str()) {
        ("windows", "msvc") => println!("cargo:rustc-link-arg-bins=/STACK:{STACK}"),
        ("windows", "gnu") => println!("cargo:rustc-link-arg-bins=-Wl,--stack,{STACK}"),
        _ => {}
    }
}
