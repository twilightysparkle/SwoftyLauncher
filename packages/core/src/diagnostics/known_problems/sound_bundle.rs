//! F1 25 loading an engine sound bundle that is not one: it takes no sounds from it and reads through the first one's
//! null pointer. The fault addresses are on Steam build 26566308, the EA app's build of the same version and the KB
//! build.

use super::Diagnosis;
use super::crash_record::Fatal;
use super::evidence::Evidence;

const AT: [&str; 3] = [
    "F1_25.exe+0x452b4f2 ",
    "F1_25.exe+0x4521782 ",
    "F1_25.exe+0x4528c82 ",
];

pub(super) fn sound_bundle_crash(f: &Fatal) -> bool {
    f.frames
        .first()
        .is_some_and(|fault| AT.iter().any(|at| fault.contains(at)))
        && f.record.iter().any(|l| l.trim_end().ends_with("reading 0x0"))
}

pub(super) fn sound_bundle(e: &Evidence) -> Diagnosis {
    let what = match e.sound_bundles.as_slice() {
        [] => "F1 25 crashed loading an engine sound file that is not a sound bundle.".to_owned(),
        [one] => {
            format!("F1 25 crashed loading engine sounds: {one} in audio/2025/bundles is not a sound bundle.")
        }
        many => format!(
            "F1 25 crashed loading engine sounds: {} in audio/2025/bundles are not sound bundles.",
            many.join(", ")
        ),
    };
    let fix =
        "Verify the game files in Steam, or repair F1 25 in the EA app (Library > F1 25 > Manage > Repair).";
    let mut steps = vec![fix.to_owned()];
    if e.sound_bundles.is_empty() {
        steps.push("If it still crashes, turn off the addons that change engine sounds.".to_owned());
    }
    Diagnosis {
        id: "sound_bundle",
        title: "An engine sound file crashed F1 25".to_owned(),
        what,
        steps,
    }
}
