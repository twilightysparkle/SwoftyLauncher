//! F1 Manager 2024: found on Steam and the Epic Games Launcher, its own addon store under
//! `<data>/games/f1_manager_24/`, and Play that builds the addons on into the copy's `Content/Paks/~mods/`, where
//! they stay between sessions until a restore takes them out, then starts the game through Steam for a Steam copy.

pub mod addons;
pub mod applied;
pub mod bridge;
pub mod build;
pub mod build_support;
mod build_table;
pub mod car_data;
pub mod career;
pub mod conflicts;
pub mod elements;
pub mod game_sqlite;
pub mod home;
pub mod launcher;
pub mod manifest;
pub mod modules;
pub mod movies;
pub mod multiplayer;
pub mod native;
pub mod old_copies;
pub mod pak_import;
pub mod play;
pub mod plugins;
pub mod saves;
pub mod seasons;
pub mod stand_in;
pub mod steam_file;
pub mod track_pack;
pub mod tracks;
pub mod volta;

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

use super::detect::ByStores;
use super::store::Shelf;
use super::{Build, GameDef, How, Launch, Loader, Note, Setup, StaleLook, Started};
use crate::Result;
use crate::manifest::Category;

pub static DEF: GameDef = GameDef {
    info: &swofty_addon::game::F1_MANAGER_24,
    addon_kinds: &[],
    discover: super::Discover {
        categories: &[
            Category::Seasons,
            Category::Tracks,
            Category::Cars,
            Category::Helmets,
            Category::Career,
            Category::Utility,
        ],
        platforms: &[],
        code: false,
    },
    online: false,
    time_trial: false,
    levels: false,
    detect: &ByStores,
    build: Some(&Pipeline),
    loader: Some(&Gameface),
    launch: Some(&Play),
    addons: Some(&SHELF),
};

/// The game's own folder under the player's local app data, which holds its Unreal logs, crash reports and saves.
pub const SAVED_DIR: &str = "F1Manager24/Saved";

/// When set, the game's own `Saved` folder is this folder, so a test of the CLI keeps what Play places in its own
/// folder.
pub const SAVED_DIR_ENV: &str = "SWOFTY_F1M_SAVED_DIR";

/// The game's own `Saved` folder for the copy in `game_dir`: under `%LOCALAPPDATA%` on Windows, and in the Proton
/// or Wine prefix of the selected Linux copy, or [`SAVED_DIR_ENV`].
pub fn saved_dir(game_dir: &Path) -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os(SAVED_DIR_ENV).filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    if cfg!(windows) {
        return std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join(SAVED_DIR));
    }
    let files = super::heroic::installed_files();
    let heroic = super::heroic::app_in(&files, play::EXE, game_dir);
    if let Some(app) = heroic.filter(|a| a.config_root.is_some()) {
        return heroic_saved(&app);
    }
    let steamapps = game_dir.parent()?.parent()?;
    Some(
        steamapps
            .join("compatdata")
            .join(play::APP_ID.to_string())
            .join("pfx/drive_c/users/steamuser/AppData/Local")
            .join(SAVED_DIR),
    )
}

/// A Wine prefix has drive_c directly inside it. Proton can put it under pfx instead.
/// Only use an existing profile. Guessing a new one leaves the game and editor looking in different places.
fn heroic_saved(app: &super::heroic::HeroicApp) -> Option<PathBuf> {
    match heroic_saves(app).as_slice() {
        [saved] => Some(saved.clone()),
        _ => None,
    }
}

/// The `Saved` folder of each Windows user in the prefix of `app`: of the only one, there or not, else of every user
/// who has one.
fn heroic_saves(app: &super::heroic::HeroicApp) -> Vec<PathBuf> {
    let Some(prefix) = super::heroic::wine_prefix(app) else {
        return Vec::new();
    };
    let mut profiles = std::collections::BTreeSet::new();
    for base in [prefix.clone(), prefix.join("pfx")] {
        let Ok(users) = std::fs::read_dir(base.join("drive_c/users")) else {
            continue;
        };
        for user in users.flatten() {
            let local = user.path().join("AppData/Local");
            if !local.is_dir() || user.file_name().to_string_lossy().eq_ignore_ascii_case("Public") {
                continue;
            }
            if let Ok(dir) = local.canonicalize() {
                profiles.insert(dir.join(SAVED_DIR));
            }
        }
    }
    if profiles.len() > 1 {
        profiles.retain(|p| p.is_dir());
    }
    profiles.into_iter().collect()
}

/// Every `SaveGames` folder the copy in `game_dir` can read a career from. A Heroic prefix with more than one Windows
/// user has one for each, where [`saved_dir`] can't tell which one the game uses.
fn save_folders(game_dir: &Path, legendary: &[PathBuf]) -> Vec<PathBuf> {
    let heroic = super::heroic::app_in(legendary, play::EXE, game_dir).filter(|a| a.config_root.is_some());
    let set = std::env::var_os(SAVED_DIR_ENV).is_some_and(|d| !d.is_empty());
    let saved = match heroic {
        Some(app) if !set => heroic_saves(&app),
        _ => saved_dir(game_dir).into_iter().collect(),
    };
    saved.into_iter().map(|p| p.join("SaveGames")).collect()
}

/// Makes ready what the repairs need and only a build of the add-ons has, ahead of Play's own build.
fn prepare_careers(root: &Path, game_dir: &Path, folders: &[PathBuf]) -> Vec<String> {
    if saves::game_running() {
        return Vec::new();
    }
    let stock = build::stock::Paks::new(game_dir);
    seasons::advance::prepare_game_season(root, folders, &stock, &|| {
        if addons::Store::new(root).vanilla_active() {
            return Ok(());
        }
        let _held = play::applying();
        build::run(root, game_dir).map(drop)
    })
}

/// The repairs before a start, in every one of `folders`.
fn fix_careers(root: &Path, folders: &[PathBuf], running: &dyn Fn() -> bool) -> crate::games::CareerFix {
    let mut fix = crate::games::CareerFix::default();
    if !folders.iter().any(|f| f.is_dir()) {
        fix.log
            .push("no save folder was found for this copy, so no career was checked".into());
    }
    let join = |all: &mut Option<String>, line: Option<String>| {
        if let Some(line) = line {
            *all = Some(all.take().map_or(line.clone(), |all| format!("{all} {line}")));
        }
    };
    for folder in folders {
        let (repaired, log) = seasons::start::repair_feeder_all(root, folder, running);
        join(&mut fix.repaired, repaired);
        join(
            &mut fix.tutorial,
            seasons::start::release_stuck(root, folder, running),
        );
        fix.log.extend(log);
    }
    fix
}

/// The `Paks` folder in the game's own `Saved` folder, which the game mounts like `Content/Paks/`.
pub const SAVED_PAKS: &str = "Paks";

/// Where Play keeps the addon files of a copy between sessions. Both are folders the game loads `_P` paks from
/// over its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// `Content/Paks/~mods/` in the game folder.
    Mods,
    /// `Paks/` in the game's own `Saved` folder ([`saved_dir`]), outside the game folder, so Steam's file check
    /// never sees it, and outside `SaveGames/`, so Steam Cloud doesn't sync it.
    SavedPaks,
}

/// Where Play keeps the addon files: outside the game folder, which the game loads paks and IoStore containers from
/// as well (proven on the box). Files an earlier Play kept in `~mods/` move here at the next apply.
pub const PLACE: Place = Place::SavedPaks;

/// `mods` or `saved` puts the addon files in that [`Place`] in place of [`PLACE`], to try the other one.
pub const PLACE_ENV: &str = "SWOFTY_F1M_PLACE";

impl Place {
    /// [`PLACE`], or the place [`PLACE_ENV`] names. The crate's own tests use `~mods/`, inside the copy in their
    /// own folder: the `Saved` folder is outside it.
    pub fn current() -> Place {
        if cfg!(test) {
            return Place::Mods;
        }
        match std::env::var(PLACE_ENV).as_deref() {
            Ok("mods") => Place::Mods,
            Ok("saved") => Place::SavedPaks,
            _ => PLACE,
        }
    }

    /// The folder this place is for the copy in `game_dir`.
    pub fn dir(self, game_dir: &Path) -> crate::Result<PathBuf> {
        match self {
            Place::Mods => Ok(applied::mods_dir(game_dir)),
            Place::SavedPaks => saved_dir(game_dir).map(|d| d.join(SAVED_PAKS)).ok_or_else(|| {
                let hint = if cfg!(windows) {
                    "%LOCALAPPDATA% isn't set"
                } else {
                    "check the Wine prefix in Heroic and run the game there once"
                };
                crate::Error::Other(format!("can't find F1 Manager 2024's Saved folder: {hint}"))
            }),
        }
    }
}

/// The folder Play keeps the addon files in for the copy in `game_dir`.
pub fn files_dir(game_dir: &Path) -> crate::Result<PathBuf> {
    Place::current().dir(game_dir)
}

/// The F1 Manager 2024 addon store as the games seam offers it.
pub static SHELF: Shelf<manifest::Manifest> = Shelf::new();

/// The build of the addons on, in the data folder.
pub struct Pipeline;

impl Build for Pipeline {
    fn build(&self, root: &Path, game_dir: &Path) -> Result<Vec<String>> {
        let built = build::run(root, game_dir)?;
        let mut lines = built.lines;
        lines.extend(built.warnings.into_iter().map(|w| format!("warning: {w}")));
        lines.extend(
            built
                .files
                .iter()
                .map(|p| format!("built {} ({})", p.name, p.src.display())),
        );
        Ok(lines)
    }
}

/// The Swofty Core, a Coherent Gameface module the patched stock pages load.
pub struct Gameface;

impl Loader for Gameface {
    fn core_dir(&self) -> Option<PathBuf> {
        build::core_dir::find().map(|c| c.0)
    }
}

/// Applies the addons to the copy, where they stay, and starts the game through Steam for a Steam copy.
pub struct Play;

impl Launch for Play {
    fn start(&self, root: &Path, game_dir: &Path, how: How, note: Note<'_>) -> Result<Started> {
        play::start(root, game_dir, how, note)
    }

    fn tidy(&self, root: &Path) -> Vec<String> {
        play::tidy(root)
    }

    fn tidy_without_rebuild(&self, root: &Path) -> Vec<String> {
        play::tidy_without_rebuild(root)
    }

    fn fix_stuck_career(&self, root: &Path, game_dir: &Path) -> crate::games::CareerFix {
        let folders = save_folders(game_dir, &super::heroic::installed_files());
        let ours = applied::Applied::read(&addons::Store::new(root));
        let warning = applied::database_override_note(&applied::players_paks(game_dir, ours.as_ref()));
        let mut log = prepare_careers(root, game_dir, &folders);
        let mut fix = fix_careers(root, &folders, &saves::game_running);
        log.append(&mut fix.log);
        crate::games::CareerFix { warning, log, ..fix }
    }

    fn fix_placed_career(&self, root: &Path, game_dir: &Path) -> crate::games::CareerFix {
        let Some(folder) = saves::folder_for(Some(game_dir)) else {
            return crate::games::CareerFix::default();
        };
        let mut log = prepare_careers(root, game_dir, std::slice::from_ref(&folder));
        let (repaired, tutorial, repairs) = seasons::start::repair_slots(root, &folder, &saves::game_running);
        log.extend(repairs);
        log.extend(multiplayer::room_save::again("after the launcher's own check"));
        crate::games::CareerFix {
            repaired,
            tutorial,
            warning: None,
            log,
        }
    }

    fn careers_at_risk(&self, root: &Path) -> Vec<crate::games::CareerAtRisk> {
        play::careers_at_risk(root)
    }

    fn careers_needing_files(&self, root: &Path, game_dir: Option<&Path>) -> usize {
        saves::folder_for(game_dir).map_or(0, |saves| tracks::careers::needing_files(root, &saves))
    }

    fn careers_unread(&self, root: &Path, game_dir: Option<&Path>) -> Option<usize> {
        tracks::careers::unread(root, &saves::folder_for(game_dir)?)
    }

    fn stranded_careers(&self, root: &Path, game_dir: &Path) -> Vec<String> {
        match addons::Store::new(root).vanilla_active() {
            true => saves::folder_for(Some(game_dir))
                .map_or_else(Vec::new, |saves| tracks::careers::needing(root, &saves)),
            false => Vec::new(),
        }
    }

    fn old_copies(&self, root: &Path, game_dir: &Path) -> Vec<PathBuf> {
        old_copies::find(&addons::Store::new(root), game_dir)
    }

    fn move_old_copies(&self, root: &Path, game_dir: &Path) -> crate::Result<Option<PathBuf>> {
        old_copies::move_away(root, game_dir, crate::catalog::now_secs())
    }

    fn career_unloadable(&self, root: &Path, game_dir: &Path) -> Option<crate::games::UnloadableCareer> {
        tracks::careers::unloadable(
            root,
            &saves::folder_for(Some(game_dir))?,
            native::own_ids_unavailable(game_dir),
            game_dir,
        )
    }

    fn needs_steam_copy(&self, root: &Path, game_dir: &Path) -> Vec<String> {
        use build::addons::Folder;
        if !native::own_ids_unavailable(game_dir) {
            return Vec::new();
        }
        Folder::new(root)
            .installed()
            .into_iter()
            .filter(|a| tracks::own_id_tracks(&a.dir))
            .map(|a| a.id)
            .collect()
    }

    fn own_ids_unavailable(&self, game_dir: &Path) -> bool {
        native::own_ids_unavailable(game_dir)
    }

    fn native_note(&self, game_dir: &Path) -> Option<String> {
        match build_support::check(&native::exe(game_dir)) {
            build_support::Support::Unsupported => Some(
                "Swofty Std native isn't placed in this copy: its game build isn't one the native loader knows, so it \
                 would load and hook nothing. Custom tracks need the Steam copy."
                    .to_owned(),
            ),
            _ => None,
        }
    }

    fn move_career_aside(&self, root: &Path, save: &Path) -> Result<crate::games::AsideCareer> {
        tracks::careers::move_aside(root, save)
    }

    fn careers_aside(&self, root: &Path) -> Vec<crate::games::AsideCareer> {
        tracks::careers::asides(root)
    }

    fn restore_career_aside(&self, _root: &Path, aside: &crate::games::AsideCareer) -> Result<String> {
        tracks::careers::restore_aside(aside)
    }

    fn careers_to_migrate(&self, root: &Path) -> Vec<crate::games::CareerMigration> {
        saves::folder().map_or_else(Vec::new, |saves| tracks::careers::to_migrate(root, &saves))
    }

    fn migrate_careers(&self, root: &Path, answers: &[(String, i64, i64)]) -> Result<Vec<String>> {
        match saves::folder() {
            Some(saves) => tracks::careers::migrate_all(root, &saves, answers),
            None => Ok(Vec::new()),
        }
    }

    fn put_back(&self, root: &Path, risk: &crate::games::CareerAtRisk) -> Result<()> {
        tracks::careers::put_back(root, &risk.save, &risk.races)
    }

    fn mod_conflict(&self, game_dir: &Path) -> Option<String> {
        let found = conflicts::find(game_dir);
        (!found.is_empty()).then(|| conflicts::line(&found))
    }

    fn mod_warning(&self, root: &Path, game_dir: &Path) -> Option<String> {
        conflicts::ue4ss_line(root, game_dir)
    }

    fn move_mod_aside(&self, root: &Path, game_dir: &Path) -> Result<String> {
        let found = conflicts::find(game_dir);
        if found.is_empty() {
            return Err(crate::Error::Other("no conflicting mod is installed".into()));
        }
        let mut moved = Vec::new();
        for c in &found {
            moved.push(format!(
                "{} to {}",
                c.name,
                conflicts::move_aside(root, c)?.display()
            ));
        }
        Ok(format!(
            "moved {}; SWOFTY crash protection and custom tracks work again. Put it back returns them",
            moved.join(" and ")
        ))
    }

    fn mod_asides(&self, root: &Path) -> usize {
        conflicts::asides(root).len()
    }

    fn restore_mod_aside(&self, root: &Path) -> Result<String> {
        let mut back = Vec::new();
        for (kept, from) in conflicts::asides(root) {
            conflicts::put_back(&kept, &from)?;
            back.push(from.display().to_string());
        }
        Ok(format!("put back {}", back.join(" and ")))
    }

    fn stale_look(&self, root: &Path, game_dir: &Path) -> Option<StaleLook> {
        play::stale_look(root, game_dir)
    }

    fn waits_for_exit(&self, root: &Path) -> bool {
        play::waits(root)
    }

    fn follow(&self, root: &Path, game_dir: &Path, since: std::time::SystemTime) -> Option<Started> {
        play::follow(root, game_dir, since)
    }

    fn restore(&self, root: &Path) -> Result<Vec<String>> {
        play::restore(root)
    }

    fn setup(&self, root: &Path, game_dir: &Path) -> Result<Option<Setup>> {
        play::setup(root, game_dir)
    }

    fn set_up(&self, root: &Path, game_dir: &Path, note: Note<'_>) -> Result<()> {
        play::set_up(root, game_dir, note)
    }

    fn made_setup(&self, root: &Path, game_dir: &Path) -> Option<Setup> {
        applied::Applied::read(&addons::Store::new(root))
            .filter(|a| a.game_dir == game_dir && !a.files.is_empty())
            .map(|a| Setup::KeptFiles {
                files: a.files.len(),
                outside: a.files_dir() != applied::mods_dir(&a.game_dir)
                    && !a.files.iter().any(|f| native::is_native(&f.name)),
            })
    }

    fn undo_setup(&self, root: &Path, _game_dir: &Path, note: Note<'_>) -> Result<()> {
        for line in play::restore(root)? {
            note(crate::platform::ClientNote::Log(line));
        }
        Ok(())
    }
}
