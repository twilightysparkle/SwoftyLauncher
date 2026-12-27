use std::path::Path;

use crate::game_folder::baseline::sha256_opt;

use super::heal::heal_launcher;
use super::journal::staged_launchers;
use super::{EAC_BAK, EAC_EXE, ea_signed, journal_path, pin, restore_pending};

/// What stands in the anti-cheat launcher's place before a start that plays F1 25 as the EA app installed it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InPlace {
    /// A file EA signed.
    Eas,
    /// A file that is neither offline play's nor signed by EA. It is the EA app's to deal with.
    Other,
    /// No file, and offline play has no record of taking EA's.
    Nothing,
    /// EA's file is still in its backup: offline play's file, or none, is in its place.
    NotBack,
    /// EA's file is gone: offline play's file, or none, is in its place, and there is no backup.
    NoBackup,
}

/// Puts EA's anti-cheat launcher back if offline play still has it out, and reads from the file itself what stands
/// there now. A file that isn't offline play's stays as it is.
pub fn put_eas_back(data: &Path, game: &Path) -> (InPlace, Vec<String>) {
    let journal = journal_path(data);
    let (slot, backup) = (game.join(EAC_EXE), game.join(EAC_BAK));
    let mut notes = Vec::new();
    let staged = staged_launchers(&journal, game).unwrap_or_else(|e| {
        notes.push(e.to_string());
        Vec::new()
    });
    match restore_pending(data, game) {
        Ok(done) => notes.extend(done.into_iter().flatten()),
        Err(e) => notes.push(e.to_string()),
    }
    let ours = |sha: &str| staged.iter().any(|s| s == sha) || pin("f1op_stub.exe") == Some(sha);
    let mut have = sha256_opt(&slot);
    let mut taken = !staged.is_empty();
    // The record can be lost while the files are still swapped.
    let swapped = match &have {
        Ok(Some(sha)) => ours(sha),
        Ok(None) => backup.is_file(),
        Err(_) => false,
    };
    if swapped && !journal.exists() {
        taken = true;
        match heal_launcher(game, None) {
            Ok(done) => notes.extend(done),
            Err(e) => notes.push(e.to_string()),
        }
        have = sha256_opt(&slot);
    }
    let out = || match backup.is_file() {
        true => InPlace::NotBack,
        false => InPlace::NoBackup,
    };
    let state = match have {
        Ok(Some(sha)) if ours(&sha) => out(),
        Ok(Some(_)) if matches!(ea_signed(&slot), Ok(Some(true))) => InPlace::Eas,
        Ok(Some(_)) => InPlace::Other,
        Ok(None) if taken => out(),
        Ok(None) => InPlace::Nothing,
        Err(e) => {
            notes.push(e.to_string());
            match taken {
                true => InPlace::NotBack,
                false => InPlace::Other,
            }
        }
    };
    (state, notes)
}
