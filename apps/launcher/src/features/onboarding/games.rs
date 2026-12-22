//! The games step: every game the launcher supports, whether it is on this computer or in a Steam library here,
//! and the one to start with.

use std::collections::BTreeSet;
use std::path::PathBuf;

use gpui_kit::component::button::Button;
use gpui_kit::component::{Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::game::GameId;
use swofty_core::install::Source;
use swofty_i18n::{tr, trn};

use super::steps::{choice, copy, heading};
use crate::shell::Shell;
use crate::shell::play_bar::picker::art;
use crate::ui::scale::{font_px, px};
use crate::ui::theme::Palette;

const CARD_WIDTH: f32 = 300.;
const CARD_GAP: f32 = 24.;
/// Room for three cards in a row.
const CARDS_WIDTH: f32 = 3. * CARD_WIDTH + 2. * CARD_GAP;
const ART: f32 = 96.;

/// The apps in the Steam libraries here, from Steam's package cache.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum Library {
    #[default]
    Reading,
    /// No Steam here has a package cache the launcher can read.
    Unknown,
    Apps(BTreeSet<u32>),
}

impl Library {
    pub(super) fn read() -> Self {
        let roots = swofty_core::platform::steam::steam_roots();
        match swofty_core::platform::steam::licences::library_apps(&roots) {
            Some(apps) => Self::Apps(apps),
            None => Self::Unknown,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Status {
    Looking,
    /// Found here: the store of the copy Play uses, its folder and how many other copies there are.
    Installed {
        store: &'static str,
        dir: PathBuf,
        more: usize,
    },
    /// Not on this computer, but in a Steam library here.
    InLibrary,
    /// Neither found here nor in a Steam library the launcher can read. It says nothing about owning it.
    NotFound,
    /// Supported later; the launcher can't play it yet.
    Soon,
}

impl Status {
    /// What the step says for a game: its copies once looked for, then the Steam library.
    pub(super) fn of(
        detected: bool,
        copies: Vec<(&'static str, PathBuf)>,
        steam_app: Option<u32>,
        library: &Library,
    ) -> Self {
        if !detected {
            return Self::Looking;
        }
        let more = copies.len().saturating_sub(1);
        if let Some((store, dir)) = copies.into_iter().next() {
            return Self::Installed { store, dir, more };
        }
        match (library, steam_app) {
            (Library::Reading, Some(_)) => Self::Looking,
            (Library::Apps(apps), Some(app)) if apps.contains(&app) => Self::InLibrary,
            _ => Self::NotFound,
        }
    }
}

/// The game to start with when the player picks none: the first one installed, once every game before it has
/// been looked for.
pub(super) fn default_game(statuses: &[(GameId, Status)]) -> Option<GameId> {
    for (game, status) in statuses {
        match status {
            Status::Looking => return None,
            Status::Installed { .. } => return Some(*game),
            _ => {}
        }
    }
    None
}

/// What the launcher adds for `game`, in one line.
fn adds(game: GameId) -> &'static str {
    match game {
        GameId::F1_25 => tr("Addons, mods and tracks, profiles, the DB Editor and online time trials."),
        GameId::Overcooked2 => tr("Addons, custom levels to play and share, and a level editor in the game."),
        GameId::F1Manager24 => {
            tr("Addons, custom tracks, the DB Editor for your careers and a SWOFTY menu in the game.")
        }
    }
}

fn store_page(app: u32) -> String {
    format!("https://store.steampowered.com/app/{app}/")
}

fn f1_store(source: Source) -> &'static str {
    match source {
        Source::Steam => "Steam",
        Source::EaApp => "EA app",
        Source::Unknown => tr("Folder"),
    }
}

impl Shell {
    pub(super) fn game_statuses(&self, library: &Library) -> Vec<(GameId, Status)> {
        let offered = self.games.offered();
        GameId::ALL
            .into_iter()
            .map(|game| {
                let steam = game.info().steam_app_id();
                let status = if !offered.contains(&game) {
                    Status::Soon
                } else if let Some(side) = self.games.side_of(game) {
                    let mut copies: Vec<_> = side
                        .copies
                        .iter()
                        .map(|c| (c.store.map_or(tr("Folder"), |s| s.name()), c.dir.clone()))
                        .collect();
                    if let Some(i) = side
                        .copy()
                        .and_then(|c| side.copies.iter().position(|o| o.dir == c.dir))
                    {
                        copies.swap(0, i);
                    }
                    Status::of(side.detected, copies, steam, library)
                } else {
                    let mut copies: Vec<_> = self
                        .game
                        .copies
                        .iter()
                        .map(|c| (f1_store(c.source), c.dir.clone()))
                        .collect();
                    if let Some(i) = self
                        .game
                        .install
                        .as_ref()
                        .and_then(|a| self.game.copies.iter().position(|c| c.dir == a.dir))
                    {
                        copies.swap(0, i);
                    }
                    Status::of(self.game.detected, copies, steam, library)
                };
                (game, status)
            })
            .collect()
    }

    pub(super) fn onboarding_pick_game(&mut self, game: GameId, cx: &mut Context<Self>) {
        if let Some(wizard) = &mut self.overlays.onboarding {
            wizard.game = Some(game);
        }
        cx.notify();
    }

    /// The game onboarding starts the launcher on: the one picked, else the first one installed.
    pub(super) fn onboarding_game(&self) -> Option<GameId> {
        let wizard = self.overlays.onboarding.as_ref()?;
        wizard
            .game
            .or_else(|| default_game(&self.game_statuses(&wizard.library)))
    }

    pub(super) fn games_step(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        self.draw_cards(cx);
        let picked = self.onboarding_game();
        let library = self
            .overlays
            .onboarding
            .as_ref()
            .map(|w| w.library.clone())
            .unwrap_or_default();
        let cards = self
            .game_statuses(&library)
            .into_iter()
            .map(|(game, status)| self.game_card(game, status, picked == Some(game), p, cx));
        v_flex()
            .w_full()
            .items_center()
            .gap(px(28.))
            .max_w(px(CARDS_WIDTH))
            .child(heading(
                tr("Your games"),
                tr("Pick the game to start with. You can switch any time from the bottom left."),
                p,
            ))
            .child(
                h_flex()
                    .flex_wrap()
                    .items_stretch()
                    .justify_center()
                    .gap(px(CARD_GAP))
                    .children(cards),
            )
    }

    fn game_card(
        &self,
        game: GameId,
        status: Status,
        selected: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let info = game.info();
        let (colour, line) = match &status {
            Status::Looking => (p.text_muted, tr("Looking…").to_owned()),
            Status::Installed { .. } => (p.success, tr("Installed").to_owned()),
            Status::InLibrary => (p.accent, tr("In your Steam library").to_owned()),
            Status::NotFound => (p.text_placeholder, tr("Not found on this computer").to_owned()),
            Status::Soon => (p.text_placeholder, tr("Coming soon").to_owned()),
        };
        let (detail, dir) = match &status {
            Status::Installed { store, dir, more } => (
                Some(match more {
                    0 => (*store).to_owned(),
                    n => format!(
                        "{store} · {}",
                        trn(*n, "{count} more copy", "{count} more copies")
                    ),
                }),
                Some(dir.display().to_string()),
            ),
            Status::InLibrary => (Some(tr("Not installed").to_owned()), None),
            _ => (None, None),
        };
        let app = info.steam_app_id();
        let action = match (&status, app) {
            (Status::NotFound, Some(app)) => Some(
                Button::new(SharedString::from(format!("onboarding-get-{}", info.id)))
                    .outline()
                    .small()
                    .label(tr("Get it"))
                    .on_click(move |_, _, cx| cx.open_url(&store_page(app))),
            ),
            (Status::InLibrary, Some(app)) => Some(
                Button::new(SharedString::from(format!("onboarding-install-{}", info.id)))
                    .outline()
                    .small()
                    .label(tr("Install in Steam"))
                    .on_click(move |_, _, cx| cx.open_url(&format!("steam://install/{app}"))),
            ),
            _ => None,
        };
        let pickable = status != Status::Soon;
        let status_row = h_flex()
            .gap(px(8.))
            .items_center()
            .text_size(font_px(14.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(colour)
            .child(div().size(px(8.)).rounded_full().bg(colour))
            .child(line);
        choice(format!("onboarding-game-{}", info.id).into(), selected, p)
            .w(px(CARD_WIDTH))
            .max_w_full()
            .p(px(24.))
            .when(!pickable, |d| d.opacity(0.6))
            .child(
                v_flex()
                    .items_center()
                    .gap(px(12.))
                    .child(art(self.art_of(game), ART, p))
                    .child(copy(info.name, 20., p.text).font_weight(FontWeight::SEMIBOLD))
                    .child(copy(adds(game), 13., p.text_muted).min_h(px(36.)))
                    .child(status_row)
                    .child(
                        v_flex()
                            .w_full()
                            .min_h(px(34.))
                            .items_center()
                            .text_size(font_px(12.))
                            .text_color(p.text_placeholder)
                            .children(detail)
                            .children(dir.map(|dir| {
                                div()
                                    .w_full()
                                    .text_center()
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_ellipsis_start()
                                    .child(dir)
                            })),
                    )
                    .child(div().h(px(28.)).children(action)),
            )
            .when(pickable, |d| {
                d.on_click(cx.listener(move |this, _, _, cx| this.onboarding_pick_game(game, cx)))
            })
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use swofty_core::game::GameId;

    use super::{Library, Status, default_game};

    fn apps(ids: &[u32]) -> Library {
        Library::Apps(ids.iter().copied().collect())
    }

    #[test]
    fn a_game_is_looked_for_then_installed_with_its_first_copy() {
        assert_eq!(
            Status::of(false, Vec::new(), Some(1), &apps(&[1])),
            Status::Looking
        );
        let copies = vec![("Steam", PathBuf::from("/a")), ("Folder", PathBuf::from("/b"))];
        assert_eq!(
            Status::of(true, copies, Some(1), &Library::Reading),
            Status::Installed {
                store: "Steam",
                dir: PathBuf::from("/a"),
                more: 1
            }
        );
    }

    #[test]
    fn a_game_not_here_is_in_the_library_only_when_steam_lists_it() {
        assert_eq!(
            Status::of(true, Vec::new(), Some(728_880), &apps(&[728_880])),
            Status::InLibrary
        );
        assert_eq!(
            Status::of(true, Vec::new(), Some(728_880), &apps(&[7])),
            Status::NotFound
        );
        assert_eq!(
            Status::of(true, Vec::new(), Some(728_880), &Library::Unknown),
            Status::NotFound
        );
        assert_eq!(
            Status::of(true, Vec::new(), Some(728_880), &Library::Reading),
            Status::Looking
        );
        assert_eq!(
            Status::of(true, Vec::new(), None, &Library::Reading),
            Status::NotFound
        );
    }

    #[test]
    fn the_default_is_the_first_installed_game_once_the_ones_before_it_are_known() {
        let installed = Status::Installed {
            store: "Steam",
            dir: PathBuf::from("/oc2"),
            more: 0,
        };
        let oc2 = (GameId::Overcooked2, installed.clone());
        assert_eq!(
            default_game(&[(GameId::F1_25, Status::Looking), oc2.clone()]),
            None
        );
        assert_eq!(
            default_game(&[(GameId::F1_25, Status::NotFound), oc2.clone()]),
            Some(GameId::Overcooked2)
        );
        assert_eq!(
            default_game(&[(GameId::F1_25, installed), oc2]),
            Some(GameId::F1_25)
        );
        assert_eq!(default_game(&[(GameId::F1_25, Status::InLibrary)]), None);
    }
}
