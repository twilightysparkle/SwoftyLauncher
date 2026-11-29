use super::super::overlay_rival::hidden_overlay;
use super::*;

const RTSS_OFF: &str = "\
2026-11-29 10:00:01.000 [1] [overlay] off: RTSSHooks64.dll hooks the game's Present, so the present hook is not armed and nothing draws over the game while RivaTuner Statistics Server is running: overlay addons (on_paint is unavailable), the game and the addons' other features run as before. Close RivaTuner Statistics Server and MSI Afterburner to draw again
";

fn names(of: &[&str]) -> Vec<String> {
    of.iter().map(|n| (*n).to_owned()).collect()
}

#[test]
fn an_overlay_addon_held_off_by_rtss_is_named_with_the_fix() {
    let d = hidden_overlay(&ev(RTSS_OFF, &[]), &names(&["F1 Broadcast Overlay"])).expect("recognised");
    assert_eq!(d.id, "overlay_rtss");
    assert!(
        d.what
            .contains("F1 Broadcast Overlay could not draw over the game"),
        "{}",
        d.what
    );
    assert!(
        d.steps[0].contains("Exit RivaTuner Statistics Server and MSI Afterburner"),
        "{:?}",
        d.steps
    );
    assert!(
        d.steps[1].contains("add F1_25.exe in it and set its Application detection level to None"),
        "{:?}",
        d.steps
    );
}

#[test]
fn no_overlay_addon_or_another_reason_for_off_is_not_this_problem() {
    assert!(hidden_overlay(&ev(RTSS_OFF, &[]), &[]).is_none());
    for log in [
        "",
        "2026-11-29 10:00:01.000 [1] [overlay] the overlay feature is experimental and off; the HUD present hook is not armed\n",
        "2026-11-29 10:00:01.000 [1] [overlay] off: dxgi.dll hooks the game's Present, so the present hook is not armed and nothing draws over the game while RivaTuner Statistics Server is running: overlay addons (on_paint is unavailable),\n",
        "2026-11-29 10:00:01.000 [1] [overlay] off: RTSSHooks64.dll hooks the game's Present, so nothing draws: the main menu panel,\n",
    ] {
        assert!(hidden_overlay(&ev(log, &[]), &names(&["A"])).is_none(), "{log}");
    }
}
