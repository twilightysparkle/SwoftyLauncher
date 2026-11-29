use super::Diagnosis;
use super::evidence::Evidence;
use super::wording::list;

const OFF: &str = "[overlay] off: ";
const ADDONS_ON: &str = "overlay addons (on_paint is unavailable)";

pub fn hidden_overlay(e: &Evidence, addons: &[String]) -> Option<Diagnosis> {
    if addons.is_empty() || !rtss_held_the_overlay(&e.loader) {
        return None;
    }
    let names = list(addons);
    Some(Diagnosis {
        id: "overlay_rtss",
        title: "RivaTuner Statistics Server kept the overlay off".to_owned(),
        what: format!(
            "RivaTuner Statistics Server was running, so {names} could not draw over the game in this session. \
             The game and the addons' other features ran as normal."
        ),
        steps: vec![
            "Exit RivaTuner Statistics Server and MSI Afterburner from the system tray, then press Play."
                .to_owned(),
            "To keep RivaTuner Statistics Server running for other games, add F1_25.exe in it and set its \
             Application detection level to None, then start the game again."
                .to_owned(),
        ],
    })
}

fn rtss_held_the_overlay(loader: &str) -> bool {
    loader.lines().any(|l| {
        l.find(OFF).is_some_and(|at| {
            let rest = &l[at + OFF.len()..];
            rest.to_ascii_lowercase().starts_with("rtsshooks") && rest.contains(ADDONS_ON)
        })
    })
}
