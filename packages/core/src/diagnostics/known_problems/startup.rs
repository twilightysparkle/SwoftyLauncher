//! F1 25 startup failures before the game window opens.

use crate::diagnostics::launch::LoaderSeen;

use super::graphics::graphics_started;
use super::wording::{VERIFY, name};
use super::{Crash, Diagnosis};

pub(super) fn packed_game_data(c: &Crash) -> Option<Diagnosis> {
    let e = c.evidence;
    let (id, packed) = e.packed.first()?;
    let in_game = c
        .fatal
        .module
        .as_deref()
        .is_some_and(|m| m.eq_ignore_ascii_case(crate::GAME_EXE));
    if !in_game || LoaderSeen::scan(&e.loader).window || graphics_started(c) {
        return None;
    }
    let addon = name(e, id);
    let files = packed.names();
    let made_for = packed
        .other
        .as_ref()
        .map(|o| format!(" {addon} is made for {}, not F1 25 (it has {}).", o.game, o.sign))
        .unwrap_or_default();
    let mut steps = vec![format!("Turn off {addon} in your profile, then press Play.")];
    if packed.other.is_some() {
        steps.push(format!(
            "A mod made for another F1 game doesn't work in F1 25. Remove {addon} on the Addons page."
        ));
    }
    steps.push(VERIFY.to_owned());
    Some(Diagnosis {
        id: "packed_game_data",
        title: format!("{addon} stopped F1 25 from starting"),
        what: format!(
            "F1 25 closed itself as it started, before it set up its graphics. {addon} is on in your profile and \
             carries its own {files}, the file that holds F1 25's packed game data, and F1 25 can't start with \
             that file replaced.{made_for}"
        ),
        steps,
    })
}

// Steam 26566308, Game_Startup_InitSequence+0x148, after AttachStorageManager
// and before Ne_Load_SystemConfigXml. This build often ships without launcher symbols.
// A failed attach doesn't tell us whether a particular file was missing or locked.
pub(super) fn storage_startup(c: &Crash) -> Option<Diagnosis> {
    if !c.on_windows
        || !c.evidence.loader.contains("before the game's window")
        || !super::crash_record::frames_start_with(&c.fatal, 0, &[0x391a834, 0x43c2c78, 0x43e30c1])
    {
        return None;
    }
    Some(Diagnosis {
        id: "storage_startup",
        title: "F1 25 couldn't start its storage manager".to_owned(),
        what: "The game closed before opening its window. This error doesn't tell us whether any save is damaged."
            .to_owned(),
        steps: vec![
            "Restart Windows, open Steam, then launch F1 25 once without addons before rejoining the room."
                .to_owned(),
            "Check free space on the Windows drive and the game drive. If Documents syncs with OneDrive, wait for it to finish."
                .to_owned(),
            VERIFY.to_owned(),
        ],
    })
}

// Steam 26566308, Game_Startup_InitSequence+0x2f3 and +0x372: a startup job past
// the job system's 15 s limit, which the core's slow load guard holds open when
// the job then finishes. The warning tells this abort from another step's error.
// A job past the guard's own limit ends in the same abort, called by the guard.
pub(super) fn slow_load(c: &Crash) -> Option<Diagnosis> {
    let gave_up = c
        .evidence
        .loader
        .contains("[boot] slow load guard: the startup job")
        && c.evidence.loader.contains("had not finished after");
    let timed_out = c.evidence.loader.contains("The signal timed out")
        && [0x43c2e23, 0x43c2ea2]
            .iter()
            .any(|step| super::crash_record::frames_start_with(&c.fatal, 0, &[0x391a834, *step, 0x43e30c1]));
    if !c.on_windows || !c.evidence.loader.contains("before the game's window") || !(gave_up || timed_out) {
        return None;
    }
    Some(Diagnosis {
        id: "slow_load",
        title: "F1 25 took too long to load".to_owned(),
        what: "F1 25 took too long to load and closed itself.".to_owned(),
        steps: vec!["Close other programs and try again; an SSD helps.".to_owned()],
    })
}
