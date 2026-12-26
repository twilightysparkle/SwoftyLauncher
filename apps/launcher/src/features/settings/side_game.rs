//! The Game category of a game other than F1 25: the copy Play uses, starting its store, and the change Play
//! made on this computer for it, such as Overcooked 2's Steam launch option or the addon files F1 Manager 2024's
//! Play keeps where the game loads mods from.

use gpui_kit::component::button::Button;
use gpui_kit::component::switch::Switch;
use gpui_kit::*;
use swofty_core::game::{GameId, StoreId};
use swofty_core::games::{Found, Setup};
use swofty_i18n::{tr, trf, trn};

use super::form::{Choice, SettingRow, ValuePill, select};
use super::group::Group;
use crate::shell::Shell;
use crate::shell::games::{Side, store_label};

/// What the copy picker calls a copy: its store and build.
fn copy_label(copy: &Found) -> String {
    match copy.build_id {
        Some(build) => trf!(
            "{store} · build {build}",
            store = store_label(copy.store),
            build = build
        ),
        None => store_label(copy.store).to_owned(),
    }
}

/// Whether a copy, or a game not found yet, can have a Steam launch option: Steam's copies on Linux, where Play
/// starts the game through Steam with it.
fn takes_launch_option(copy: Option<&Found>) -> bool {
    cfg!(target_os = "linux") && copy.is_none_or(|c| matches!(c.store, Some(StoreId::Steam { .. })))
}

impl Shell {
    pub(super) fn settings_side_game(&self, game: GameId, cx: &mut Context<Self>) -> Vec<Group> {
        let Some(side) = self.games.side_of(game) else {
            return Vec::new();
        };
        let sold_on_steam = side
            .def
            .info
            .stores
            .iter()
            .any(|s| matches!(s, StoreId::Steam { .. }));
        let start = sold_on_steam.then(|| {
            SettingRow::new(tr("Start Steam automatically"))
                .description(tr(
                    "When you press Play. F1 25 has the same setting, and changing one changes both.",
                ))
                .control(
                    Switch::new(SharedString::from(format!(
                        "settings-start-store-{}",
                        side.def.info.id
                    )))
                    .checked(self.prefs.start_store)
                    .on_click(
                        cx.listener(|this, on: &bool, window, cx| this.set_start_store(*on, window, cx)),
                    ),
                )
        });
        let starting = Group::new(tr("Starting the game"))
            .row(self.settings_side_copy(side, cx))
            .row(self.settings_side_add_folder(side, cx))
            .maybe(start);
        std::iter::once(starting)
            .chain(self.settings_side_launch_option(side, cx))
            .chain(self.settings_side_rooms(side, cx))
            .chain(self.settings_side_native_note(side))
            .chain(self.settings_side_kept_files(side, cx))
            .collect()
    }

    /// F1 Manager 2024's multiplayer settings, shown once the player is signed in.
    fn settings_side_rooms(&self, side: &Side, cx: &mut Context<Self>) -> Option<Group> {
        if side.game() != GameId::F1Manager24 || !self.signed_in() {
            return None;
        }
        let auto = Switch::new("settings-room-addons-auto")
            .checked(self.prefs.room_addons_auto)
            .on_click(cx.listener(|this, on: &bool, window, cx| this.set_room_addons_auto(*on, window, cx)));
        Some(
            Group::new(tr("Multiplayer")).row(
                SettingRow::new(tr("Install a room's addons automatically"))
                    .description(tr(
                        "On by default. When you join a room, the launcher installs the addon versions the room plays with, also over a newer version you have. Your own copy of an addon stays until you press Get room addons. When off, Get room addons on the Multiplayer page installs them",
                    ))
                    .control(auto),
            ),
        )
    }

    /// A way to point the launcher at a copy it didn't find, by the folder that holds the game's exe.
    fn settings_side_add_folder(&self, side: &Side, cx: &mut Context<Self>) -> SettingRow {
        let game = side.game();
        SettingRow::new(tr("Add another folder"))
            .description(trf!(
                "A copy of {game} the launcher didn't find, from the folder that holds {exe}.",
                game = side.def.info.name,
                exe = side.def.info.exes.first().copied().unwrap_or_default()
            ))
            .control(
                Button::new(SharedString::from(format!(
                    "settings-add-folder-{}",
                    side.def.info.id
                )))
                .outline()
                .label(tr("Add folder…"))
                .on_click(cx.listener(move |this, _, window, cx| this.add_game_folder(game, window, cx))),
            )
    }

    /// The copy Play uses, picked from the copies found while there are more than one and the game isn't running.
    fn settings_side_copy(&self, side: &Side, cx: &mut Context<Self>) -> SettingRow {
        let row = SettingRow::new(tr("Game copy"));
        if !side.detected {
            return row.description(tr("Looking for the game…"));
        }
        let Some(copy) = side.copy() else {
            return row
                .description(tr("Not in Steam or the Epic Games Launcher"))
                .control(ValuePill::new(tr("Not found")));
        };
        let row = row.description(copy.dir.display().to_string());
        if side.copies.len() < 2 || side.run.is_some() || side.starting {
            return row.control(ValuePill::new(copy_label(copy)));
        }
        let shell = cx.entity().downgrade();
        let game = side.game();
        let choices = side
            .copies
            .iter()
            .map(|c| {
                let (shell, dir) = (shell.clone(), c.dir.clone());
                Choice::new(copy_label(c), c.dir == copy.dir, move |_, cx| {
                    shell
                        .update(cx, |s, cx| s.pick_side_copy(game, dir.clone(), cx))
                        .ok();
                })
            })
            .collect();
        row.control(select(
            SharedString::from(format!("settings-copy-{}", side.def.info.id)),
            choices,
        ))
    }

    /// Why the launcher places no native files in this copy, when it doesn't.
    fn settings_side_native_note(&self, side: &Side) -> Option<Group> {
        let why = side.native_note.clone()?;
        Some(
            Group::new(tr("Native code"))
                .row(SettingRow::new(tr("Not placed in this copy")).description(why)),
        )
    }

    /// The Steam launch option Play sets for a Steam copy, with a way to take it back once set.
    fn settings_side_launch_option(&self, side: &Side, cx: &mut Context<Self>) -> Option<Group> {
        let name = side.def.info.name;
        let row = SettingRow::new(tr("Steam launch option"));
        let row = match &side.made_setup {
            Some(Setup::SteamLaunchOption { .. }) => {
                let game = side.game();
                let remove = Button::new(SharedString::from(format!("settings-undo-setup-{}", side.def.info.id)))
                    .outline()
                    .label(tr("Remove"))
                    .on_click(cx.listener(move |this, _, window, cx| this.undo_side_setup(game, window, cx)));
                row.description(trf!(
                    "Steam starts {game} through Swofty Launcher, so Steam's overlay and invites work. Removing it keeps the rest of your launch options; Play sets it again.",
                    game = name
                ))
                .control(remove)
            }
            None if side.game() != GameId::F1Manager24 && side.detected && takes_launch_option(side.copy()) => row
                .description(trf!(
                    "Play asks to set it the first time it starts {game} through Steam, so Steam's overlay and invites work.",
                    game = name
                ))
                .control(ValuePill::new(tr("Not set"))),
            None | Some(Setup::KeptFiles { .. }) => return None,
        };
        Some(Group::new(tr("Steam")).row(row))
    }

    /// The addon files F1 Manager 2024's Play keeps where the game loads mods from, with a way to take them out.
    fn settings_side_kept_files(&self, side: &Side, cx: &mut Context<Self>) -> Option<Group> {
        if side.game() != GameId::F1Manager24 {
            return None;
        }
        let name = side.def.info.name;
        let row = match &side.made_setup {
            Some(Setup::KeptFiles { files, outside }) => {
                let game = side.game();
                let files = trn(*files, "{count} addon file", "{count} addon files");
                let (title, label, description) = if *outside {
                    (
                        tr("Addon files"),
                        tr("Remove addon files"),
                        trf!(
                            "Swofty Launcher keeps {files} in {game}'s Saved folder in your app data, where the game loads mods from, so it has your addons however it starts. The game folder is never changed, except for Swofty Std native's files while an addon that needs them is on. Removing takes them all out; Play or an addon change puts them back.",
                            files = files,
                            game = name
                        ),
                    )
                } else {
                    (
                        tr("Addon files in the game folder"),
                        tr("Restore game files"),
                        trf!(
                            "Swofty Launcher keeps {files} in {game}'s folder, so the game has your addons however it starts. Restoring takes them out and leaves only the game's own files and yours; Play or an addon change puts them back.",
                            files = files,
                            game = name
                        ),
                    )
                };
                let undo = Button::new(SharedString::from(format!("settings-undo-setup-{}", side.def.info.id)))
                    .outline()
                    .label(label)
                    .loading(side.checking_undo)
                    .on_click(cx.listener(move |this, _, window, cx| this.undo_side_setup(game, window, cx)));
                SettingRow::new(title).description(description).control(undo)
            }
            _ => SettingRow::new(tr("Addon files"))
                .description(trf!(
                    "None kept yet. Turning an addon on or pressing Play puts them in {game}'s Saved folder in your app data, where the game loads mods from. The game folder is never changed, except for Swofty Std native's files while an addon that needs them is on.",
                    game = name
                ))
                .control(ValuePill::new(tr("None"))),
        };
        Some(Group::new(tr("Addons")).row(row))
    }
}
