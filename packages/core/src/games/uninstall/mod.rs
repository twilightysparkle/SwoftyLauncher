use std::path::Path;

use swofty_addon::game::GameId;

use super::{Found, Probe, f1_manager_24};
use crate::session::Config;

#[cfg(test)]
mod tests;

#[derive(Debug, Default)]
pub struct Report {
    pub lines: Vec<String>,
    pub left: Vec<String>,
    pub warnings: Vec<String>,
}

pub fn run(root: &Path, config: &Config) -> Report {
    let probe = Probe::here(config);
    let mut report = Report::default();
    for def in super::ALL {
        let found = def.find(&probe);
        match def.info.game {
            GameId::F1Manager24 => f1_manager(root, &found, &mut report),
            GameId::F1_25 => f1_25(root, &found, &mut report),
            GameId::Overcooked2 => overcooked_2(root, def, &found, &mut report),
        }
    }
    report
}

fn f1_manager(root: &Path, found: &[Found], report: &mut Report) {
    let name = f1_manager_24::DEF.info.name;
    let careers = f1_manager_24::DEF.launch.map_or(0, |launch| {
        launch.careers_needing_files(root, found.first().map(|copy| copy.dir.as_path()))
    });
    if careers > 0 {
        report
            .warnings
            .push(format!("{name}: {}", super::needs_files_warning(careers)));
    }
    match f1_manager_24::play::restore(root) {
        Ok(lines) => report
            .lines
            .extend(lines.into_iter().map(|l| format!("{name}: {l}"))),
        Err(e) => {
            report.left.push(format!("{name}: {e}"));
            report.left.extend(by_hand(found));
            return;
        }
    }
    for copy in found {
        let swept = f1_manager_24::applied::sweep(&copy.dir);
        report
            .lines
            .extend(swept.into_iter().map(|l| format!("{name}: {l}")));
        if f1_manager_24::stand_in::stands_in(&copy.dir) {
            report.left.push(format!(
                "{name} in {}: KeplerAPI.dll is still the launcher's stand-in; {VERIFY}",
                copy.dir.display()
            ));
        }
    }
}

const VERIFY: &str = "verify the game's files in Steam or Epic, which puts its own KeplerAPI.dll back";

fn by_hand(found: &[Found]) -> Vec<String> {
    let mut out = Vec::new();
    for copy in found {
        let saved = f1_manager_24::saved_dir(&copy.dir).map(|d| d.join(f1_manager_24::SAVED_PAKS));
        let mut lines = vec![format!(
            "delete the zzzz_swofty_* files in {}",
            f1_manager_24::applied::mods_dir(&copy.dir).display()
        )];
        lines.extend(saved.map(|d| format!("delete the zzzz_swofty_* files in {}", d.display())));
        lines.push(format!(
            "delete version.dll and the swofty folder in {}",
            f1_manager_24::native::win64_dir(&copy.dir).display()
        ));
        if f1_manager_24::stand_in::stands_in(&copy.dir) {
            lines.push(VERIFY.to_owned());
        }
        for line in lines {
            if !out.contains(&line) {
                out.push(line);
            }
        }
    }
    out
}

fn f1_25(root: &Path, found: &[Found], report: &mut Report) {
    let name = super::f1_25::DEF.info.name;
    for copy in found {
        let game = match crate::install::Game::locate(root, copy.dir.clone()) {
            Ok(game) => game,
            Err(e) => {
                report.left.push(format!("{name} in {}: {e}", copy.dir.display()));
                continue;
            }
        };
        match crate::game_folder::recovery::restore(root, &game) {
            Ok(done) => {
                report
                    .lines
                    .extend(done.notes.into_iter().map(|n| format!("{name}: {n}")));
                report.left.extend(
                    done.left
                        .iter()
                        .map(|d| format!("{name} in {}: {d}", copy.dir.display())),
                );
            }
            Err(e) => report.left.push(format!("{name} in {}: {e}", copy.dir.display())),
        }
    }
}

fn overcooked_2(root: &Path, def: &'static super::GameDef, found: &[Found], report: &mut Report) {
    let Some(launch) = def.launch else { return };
    let name = def.info.name;
    for copy in found {
        if launch.made_setup(root, &copy.dir).is_none() {
            continue;
        }
        let mut note = |n: crate::platform::ClientNote| {
            if let crate::platform::ClientNote::Log(l) = n {
                report.lines.push(format!("{name}: {l}"));
            }
        };
        match launch.undo_setup(root, &copy.dir, &mut note) {
            Ok(()) => report.lines.push(format!(
                "{name}: took the launcher out of its Steam launch option"
            )),
            Err(e) => report.left.push(format!(
                "{name}: {e}; clear the launch option in the game's Properties in Steam"
            )),
        }
    }
}
