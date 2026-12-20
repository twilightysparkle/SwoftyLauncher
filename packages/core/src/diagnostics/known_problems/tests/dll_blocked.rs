use super::super::dll_blocked::{blocked_dlls, dll_blocked};
use super::*;

const CORE: &str = "\
2026-12-20 10:23:07.900 [ 2320] addon swofty_core.dll: loading C:\\Games\\F1_25\\swofty\\swofty_core.dll
2026-12-20 10:23:07.957 [ 2320] addon swofty_core.dll: LoadLibrary failed, error 4551
";

const ADDON: &str = "\
2026-12-20 10:23:07.957 [ 2320] addon swofty_progressive.dll: LoadLibrary failed, error 4551
2026-12-20 10:23:07.958 [ 2320] addon other.dll: LoadLibrary failed, error 126
2026-12-20 10:23:07.959 [ 2320] addon reg.dll: exports SwoftyAddonRegister, but LoadLibrary failed, error 1260
";

#[test]
fn a_blocked_core_says_mods_could_not_load_and_names_the_fix() {
    let d = dll_blocked(&ev(CORE, &[])).expect("recognised");
    assert_eq!(d.id, "dll_blocked");
    assert!(d.what.contains("swofty_core.dll"), "{}", d.what);
    assert!(d.what.contains("no mods could load at all"), "{}", d.what);
    assert!(d.steps[0].contains("Smart App Control"), "{:?}", d.steps);
    assert!(!d.text().to_lowercase().contains("antivirus"));
}

#[test]
fn a_blocked_addon_dll_is_named_by_its_addon() {
    let mut e = ev(ADDON, &[]);
    e.plugins
        .insert("swofty_progressive.dll".to_owned(), "prog".to_owned());
    e.names.insert("prog".to_owned(), "Progressive Career".to_owned());
    let d = dll_blocked(&e).expect("recognised");
    assert!(
        d.what.contains("Progressive Career (swofty_progressive.dll)"),
        "{}",
        d.what
    );
    assert!(d.what.contains("reg.dll"), "{}", d.what);
    assert!(!d.what.contains("other.dll"), "{}", d.what);
    assert!(!d.what.contains("no mods could load at all"), "{}", d.what);
}

#[test]
fn other_load_errors_are_not_a_policy_block() {
    assert!(blocked_dlls("addon a.dll: LoadLibrary failed, error 126\n").is_empty());
    assert!(dll_blocked(&ev("", &[])).is_none());
    assert_eq!(blocked_dlls(&format!("{CORE}{CORE}")), vec!["swofty_core.dll"]);
}
