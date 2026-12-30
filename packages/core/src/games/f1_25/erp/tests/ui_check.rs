use super::*;

// A screen `page` with a node `logo`, ids fixed; `edit` changes it after.
fn page(edit: &dyn Fn(&mut Node)) -> Vec<u8> {
    use crate::ui::node::{NodeExt, arr, fix_ids, node, ui_bytes};
    let mut scr = node("page", "UISC", vec![], vec![], &[], &[]);
    scr.a_mut().unwrap()[crate::ui::node::CHILDREN] =
        arr(vec![node("logo", "UIGP", vec![], vec![], &[], &[])]);
    fix_ids(&mut scr, None);
    edit(&mut scr);
    ui_bytes(vec![scr]).unwrap()
}

fn check_page_edit(name: &str, edited: Vec<u8>) -> Result<Vec<String>> {
    check_page_edit_kept(name, edited, None)
}

fn check_page_edit_kept(name: &str, edited: Vec<u8>, kept: Option<&Path>) -> Result<Vec<String>> {
    let root = std::env::temp_dir().join(format!("swofty-checkui-{name}-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let (game, addon) = (root.join("game"), root.join("addon"));
    let (erp_rel, ui) = (
        "2025_asset_groups/ui_package/t.erp",
        "eaid://ui_package/screens/t.ui",
    );
    std::fs::create_dir_all(game.join("2025_asset_groups/ui_package")).unwrap();
    std::fs::create_dir_all(&addon).unwrap();
    std::fs::write(game.join(erp_rel), typed_erp("UIDF", &[(ui, page(&|_| {}))])).unwrap();
    std::fs::write(addon.join("t.ui"), edited).unwrap();
    let original = |rel: &str| game.join(rel);
    let resolve = |s: &Source| Ok(s.resolve(&addon)?);
    let mut b = ErpBuild::new(&original);
    let op = &erp_ops(&format!(
        r#"{{"schema_version":1,"ops":[{{"op":"replace-resource","erp":"{erp_rel}","resource":"{ui}","source":"t.ui"}}]}}"#
    ))[0];
    b.apply_for(op, "t.mod", &resolve).unwrap();
    let got = b.check_ui(&|origin| format!("Mod <{origin}>"), kept);
    std::fs::remove_dir_all(&root).ok();
    got
}

#[test]
fn a_renamed_node_that_keeps_its_hashes_warns_and_names_the_addon() {
    use crate::ui::node::NodeExt;
    let renamed = page(&|scr| {
        let logo = &mut scr.slot_mut(crate::ui::node::CHILDREN).unwrap()[0];
        crate::ui::node::rename(logo, "logo2").unwrap();
    });
    let warnings = check_page_edit("renamed", renamed).unwrap();
    let stale: Vec<&String> = warnings.iter().filter(|w| w.contains("page.logo2")).collect();
    assert_eq!(stale.len(), 2, "{warnings:?}");
    for w in stale {
        assert!(
            w.starts_with(
                "Mod <t.mod>: 2025_asset_groups/ui_package/t.erp: eaid://ui_package/screens/t.ui: "
            ),
            "{w}"
        );
        assert!(w.contains("the game still finds it by the hash"), "{w}");
    }
}

fn renamed_to(name: &str) -> Vec<u8> {
    use crate::ui::node::NodeExt;
    page(&|scr| {
        let logo = &mut scr.slot_mut(crate::ui::node::CHILDREN).unwrap()[0];
        crate::ui::node::rename(logo, name).unwrap();
    })
}

#[test]
fn a_ui_check_is_kept_until_a_ui_resource_changes() {
    let kept = std::env::temp_dir().join(format!("swofty-ui-checks-{}", std::process::id()));
    std::fs::remove_dir_all(&kept).ok();
    let reports = || {
        let files = std::fs::read_dir(&kept).into_iter().flatten().flatten();
        files.map(|e| e.path()).collect::<Vec<_>>()
    };
    let check = |name: &str| check_page_edit_kept("kept", renamed_to(name), Some(&kept)).unwrap();

    let first = check("logo2");
    assert_eq!(first, check_page_edit("kept", renamed_to("logo2")).unwrap());
    assert_eq!(reports().len(), 1);
    assert_eq!(check("logo2"), first);
    // The same resources are not checked again: what the kept report says is what the build says.
    let report = reports().remove(0);
    let text = std::fs::read_to_string(&report).unwrap();
    std::fs::write(&report, text.replace("logo2", "logo9")).unwrap();
    assert!(check("logo2").iter().any(|w| w.contains("page.logo9")));

    let other = check("logo3");
    assert!(other.iter().any(|w| w.contains("page.logo3")), "{other:?}");
    assert_eq!(reports().len(), 2);

    std::fs::write(&report, b"torn").unwrap();
    assert_eq!(check("logo2"), first, "checked again");
    std::fs::remove_dir_all(&kept).ok();
}

#[test]
fn a_signal_to_a_missing_node_fails_the_build_and_names_the_addon() {
    use crate::ui::node::{NodeExt, add_events, event, fix_ids, sig};
    let broken = page(&|scr| {
        let logo = &mut scr.slot_mut(crate::ui::node::CHILDREN).unwrap()[0];
        add_events(
            logo,
            vec![event("pressed", vec![sig("page.gone", "focus", "pressed")])],
        )
        .unwrap();
        fix_ids(scr, None);
    });
    let kept = std::env::temp_dir().join(format!("swofty-checkui-broken-{}", std::process::id()));
    let err = check_page_edit("missing", broken.clone())
        .unwrap_err()
        .to_string();
    for _ in 0..2 {
        let again = check_page_edit_kept("missing", broken.clone(), Some(&kept)).unwrap_err();
        assert_eq!(again.to_string(), err);
    }
    assert!(!kept.exists(), "a broken rule is looked for in every build");
    assert!(
        err.contains("UI edit(s) break rules the game's UI loader enforces"),
        "{err}"
    );
    assert!(
        err.contains("\n  Mod <t.mod>: 2025_asset_groups/ui_package/t.erp: "),
        "{err}"
    );
    assert!(err.contains("-> missing page.gone.focus"), "{err}");
}

#[test]
fn a_finding_in_a_part_of_a_resource_is_that_resources() {
    use crate::erp::checks::found_in;
    let (erp, ui) = (
        "2025_asset_groups/ui_package/t.erp",
        "eaid://ui_package/screens/t.ui",
    );
    for at in [
        format!("{erp}: {ui}: page.logo"),
        format!("{erp}: {ui} ui#0: page.logo"),
    ] {
        assert!(found_in(&at, erp, ui), "{at}");
    }
    assert!(!found_in(&format!("{erp}: {ui}x: page"), erp, ui));
    assert!(!found_in(&format!("{erp}x: {ui}: page"), erp, ui));
}
