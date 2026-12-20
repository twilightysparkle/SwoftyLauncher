use super::Diagnosis;
use super::evidence::Evidence;
use super::stall::{BOOT_STALL_SECS, minutes, start_screen_secs};

/// The game's own message that the device is not supported, logged as a popup.
pub(super) const UNSUPPORTED_DEVICE: &str = "game message 'device_not_supported_msg'";

/// The line the core's game log writes when it stops repeating the "not found" format.
pub(super) const NOT_FOUND_SUPPRESSED: &str = "(format \"%s NOT FOUND\" logged";

const NOT_FOUND_ASSET: &str = "eaid://";
const NOT_FOUND_END: &str = " NOT FOUND";

/// How many missing game assets in one log count as a burst.
const BURST: usize = 20;

fn not_found_assets(loader: &str) -> usize {
    loader
        .lines()
        .filter(|l| l.contains(NOT_FOUND_ASSET) && l.trim_end().ends_with(NOT_FOUND_END))
        .count()
}

/// A stall on Loading... after Press any button of [`BOOT_STALL_SECS`] or more together with a burst of game assets
/// the game could not find, or its own "device not supported" message.
pub(super) fn missing_files(e: &Evidence) -> Option<Diagnosis> {
    let secs = start_screen_secs(e).filter(|s| *s >= BOOT_STALL_SECS)?;
    let missing = not_found_assets(&e.loader);
    let burst = missing >= BURST || e.loader.contains(NOT_FOUND_SUPPRESSED);
    let unsupported = e.loader.contains(UNSUPPORTED_DEVICE);
    if !burst && !unsupported {
        return None;
    }
    let mut seen = Vec::new();
    if burst {
        seen.push("could not find game animation and asset files".to_owned());
    }
    if unsupported {
        seen.push("showed its \"device not supported\" message".to_owned());
    }
    Some(Diagnosis {
        id: "missing_game_files",
        title: "F1 25 stayed on the loading screen with game files missing".to_owned(),
        what: format!(
            "F1 25 stayed on Loading... after Press any button for {} and never reached the main menu. It {} while \
             it started, which points to missing or damaged game files, not to an addon.",
            minutes(secs),
            seen.join(" and ")
        ),
        steps: vec![
            "Verify the game files: in Steam, right-click F1 25, open Properties, Installed Files, then Verify \
             integrity of game files. In the EA app, open F1 25's menu and choose Repair."
                .to_owned(),
            "Start F1 25 once from the launcher without a room. If it still stays on Loading..., send your logs \
             again from that run."
                .to_owned(),
        ],
    })
}
