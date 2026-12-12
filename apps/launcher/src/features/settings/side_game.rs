//! The Game category of a game other than F1 25: the copy Play uses, starting its store, and the change Play
//! made on this computer for it, such as Overcooked 2's Steam launch option.

use gpui_kit::component::button::Button;
use gpui_kit::component::switch::Switch;
use gpui_kit::*;
use swofty_core::game::{GameId, StoreId};
use swofty_core::games::{Found, Setup};
use swofty_i18n::{tr, trf};

use super::group::Group;
use crate::shell::Shell;
use crate::shell::games::{Side, store_label};
use crate::ui::form::{Choice, SettingRow, ValuePill, select};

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
            .maybe(start);
        std::iter::once(starting)
            .chain(self.settings_side_launch_option(side, cx))
            .collect()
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
            None if side.detected && takes_launch_option(side.copy()) => row
                .description(trf!(
                    "Play asks to set it the first time it starts {game} through Steam, so Steam's overlay and invites work.",
                    game = name
                ))
                .control(ValuePill::new(tr("Not set"))),
            None => return None,
        };
        Some(Group::new(tr("Steam")).row(row))
    }
}
