//! The Settings categories: the launcher's own under General, then each game's under the game's name, and which
//! one Settings shows when the game changes.

use gpui_kit::assets::IconName;
use swofty_core::game::GameId;
use swofty_i18n::tr;

/// A category of the launcher's own settings, the same whatever the game.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum General {
    Account,
    Privacy,
    Notifications,
    Appearance,
    Storage,
    Advanced,
    About,
}

impl General {
    const ALL: [Self; 7] = [
        Self::Account,
        Self::Privacy,
        Self::Notifications,
        Self::Appearance,
        Self::Storage,
        Self::Advanced,
        Self::About,
    ];

    fn key(self) -> &'static str {
        match self {
            Self::Account => "account",
            Self::Privacy => "privacy",
            Self::Notifications => "notifications",
            Self::Appearance => "appearance",
            Self::Storage => "storage",
            Self::Advanced => "advanced",
            Self::About => "about",
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        Some(match key {
            "account" => Self::Account,
            "privacy" | "social" => Self::Privacy,
            "notifications" | "popups" => Self::Notifications,
            "appearance" | "display" => Self::Appearance,
            "storage" => Self::Storage,
            "advanced" => Self::Advanced,
            "about" => Self::About,
            _ => return None,
        })
    }
}

/// A category of one game's settings.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GameCategory {
    Game,
    Addons,
    TimeTrial,
    Multiplayer,
}

impl GameCategory {
    const ALL: [Self; 4] = [Self::Game, Self::Addons, Self::TimeTrial, Self::Multiplayer];

    /// The categories `game` has, in rail order. F1 25 has Multiplayer only for a player who sees multiplayer
    /// (`multiplayer`); Overcooked 2 and F1 Manager 2024 have the Game category alone.
    pub(super) fn of(game: GameId, multiplayer: bool) -> Vec<Self> {
        match game {
            GameId::F1_25 => Self::ALL
                .into_iter()
                .filter(|c| multiplayer || *c != Self::Multiplayer)
                .collect(),
            GameId::Overcooked2 | GameId::F1Manager24 => vec![Self::Game],
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Game => "game",
            Self::Addons => "addons",
            Self::TimeTrial => "time-trial",
            Self::Multiplayer => "multiplayer",
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        Some(match key {
            "game" => Self::Game,
            "addons" => Self::Addons,
            "time-trial" | "timetrial" => Self::TimeTrial,
            "multiplayer" => Self::Multiplayer,
            _ => return None,
        })
    }
}

/// The category Settings shows: one of the launcher's own, or one of a game's.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Category {
    General(General),
    Game(GameId, GameCategory),
}

impl Default for Category {
    fn default() -> Self {
        Self::General(General::Account)
    }
}

impl Category {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::General(General::Account) => tr("Account"),
            Self::General(General::Privacy) => tr("Privacy & social"),
            Self::General(General::Notifications) => tr("Notifications"),
            Self::General(General::Appearance) => tr("Appearance"),
            Self::General(General::Storage) => tr("Storage"),
            Self::General(General::Advanced) => tr("Advanced"),
            Self::General(General::About) => tr("About"),
            Self::Game(_, GameCategory::Game) => tr("Game"),
            Self::Game(_, GameCategory::Addons) => tr("Addons"),
            Self::Game(_, GameCategory::TimeTrial) => tr("Time Trial"),
            Self::Game(_, GameCategory::Multiplayer) => tr("Multiplayer"),
        }
    }

    pub(super) fn description(self) -> &'static str {
        match self {
            Self::General(General::Account) => tr("How you log in, and your profile."),
            Self::General(General::Privacy) => {
                tr("Who can reach you, what friends see, and who you blocked.")
            }
            Self::General(General::Notifications) => {
                tr("Which popups show. Everything still lands in Notifications.")
            }
            Self::General(General::Appearance) => tr("Language, size and motion."),
            Self::General(General::Storage) => tr("Where Swofty keeps its files, and clearing old ones."),
            Self::General(General::Advanced) => tr("Developer tools."),
            Self::General(General::About) => tr("Version, updates and links."),
            Self::Game(GameId::F1_25, GameCategory::Game) => tr("How Play starts the game."),
            Self::Game(_, GameCategory::Game) => tr("The copy Play uses, and how Play starts it."),
            Self::Game(_, GameCategory::Addons) => tr("Profiles, and how addons update."),
            Self::Game(_, GameCategory::TimeTrial) => tr("The Swofty leaderboards for your Time Trial laps."),
            Self::Game(_, GameCategory::Multiplayer) => tr("What happens when the game crashes in a room."),
        }
    }

    pub(super) fn icon(self) -> IconName {
        match self {
            Self::General(General::Account) => IconName::UserRound,
            Self::General(General::Privacy) => IconName::Shield,
            Self::General(General::Notifications) => IconName::Bell,
            Self::General(General::Appearance) => IconName::Palette,
            Self::General(General::Storage) => IconName::HardDrive,
            Self::General(General::Advanced) => IconName::Wrench,
            Self::General(General::About) => IconName::Info,
            Self::Game(_, GameCategory::Game) => IconName::Gamepad2,
            Self::Game(_, GameCategory::Addons) => IconName::Puzzle,
            Self::Game(_, GameCategory::TimeTrial) => IconName::Timer,
            Self::Game(_, GameCategory::Multiplayer) => IconName::Flag,
        }
    }

    /// The game the category belongs to, `None` for the launcher's own.
    pub(super) fn game(self) -> Option<GameId> {
        match self {
            Self::General(_) => None,
            Self::Game(game, _) => Some(game),
        }
    }

    /// The name of the rail group the category sits under: General, or its game's name.
    pub(super) fn group(self) -> &'static str {
        group_label(self.game())
    }

    /// The category with its group, as search results name it: "F1 25 · Game".
    pub(super) fn full_label(self) -> String {
        format!("{} · {}", self.group(), self.label())
    }

    /// The name a deep link gives the category: `privacy`, or `overcooked_2:game` for a game's.
    pub(super) fn key(self) -> String {
        match self {
            Self::General(general) => general.key().to_owned(),
            Self::Game(game, category) => format!("{}:{}", game.id(), category.key()),
        }
    }

    /// The category a deep link names, such as `privacy` in `settings:privacy`. `game`, `addons`, `time-trial`
    /// and `multiplayer` are F1 25's; `overcooked_2` is that game's first category and `overcooked_2:game` names
    /// one.
    pub fn from_key(key: &str) -> Option<Self> {
        if let Some(general) = General::from_key(key) {
            return Some(Self::General(general));
        }
        let (game, category) = match key.split_once(':') {
            Some((game, category)) => (GameId::parse(game)?, GameCategory::from_key(category)?),
            None => match GameId::parse(key) {
                Some(game) => (game, GameCategory::Game),
                None => (GameId::F1_25, GameCategory::from_key(key)?),
            },
        };
        GameCategory::of(game, true)
            .contains(&category)
            .then_some(Self::Game(game, category))
    }

    /// Whether the key names its game, so the link opens that game's category whichever game is shown.
    pub(super) fn names_game(key: &str) -> bool {
        let game = key.split_once(':').map_or(key, |(game, _)| game);
        GameId::parse(game).is_some()
    }

    /// The category Settings opens on for `active` when `self` was chosen last: the same one while the rail has
    /// it under `active` or General, else the same category in `active`, else `active`'s first category.
    pub(super) fn for_game(self, active: GameId, rail: &[RailGroup]) -> Self {
        let shown = |c: Self| rail.iter().any(|g| g.categories.contains(&c));
        match self {
            Self::General(_) if shown(self) => self,
            Self::Game(game, _) if game == active && shown(self) => self,
            Self::Game(_, category) if shown(Self::Game(active, category)) => Self::Game(active, category),
            _ => rail
                .iter()
                .find(|g| g.game == Some(active))
                .and_then(|g| g.categories.first().copied())
                .unwrap_or_default(),
        }
    }
}

/// A heading in the Settings rail, General or a game, and the categories under it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RailGroup {
    pub(super) game: Option<GameId>,
    pub(super) categories: Vec<Category>,
}

/// The name a rail group shows: General, or the game's name.
pub(super) fn group_label(game: Option<GameId>) -> &'static str {
    match game {
        None => tr("General"),
        Some(game) => game.info().name,
    }
}

/// The rail's groups: General, then each game the launcher `offered`, in that order, with its categories.
pub(super) fn rail(offered: &[GameId], multiplayer: bool) -> Vec<RailGroup> {
    let general = RailGroup {
        game: None,
        categories: General::ALL.into_iter().map(Category::General).collect(),
    };
    std::iter::once(general)
        .chain(offered.iter().map(|&game| {
            RailGroup {
                game: Some(game),
                categories: GameCategory::of(game, multiplayer)
                    .into_iter()
                    .map(|c| Category::Game(game, c))
                    .collect(),
            }
        }))
        .collect()
}

/// The rail while searching: the groups that have categories in `found`, each with only those categories.
pub(super) fn found_rail(rail: &[RailGroup], found: &[(Category, usize)]) -> Vec<RailGroup> {
    rail.iter()
        .filter_map(|group| {
            let categories: Vec<Category> = group
                .categories
                .iter()
                .copied()
                .filter(|c| found.iter().any(|(f, _)| f == c))
                .collect();
            (!categories.is_empty()).then_some(RailGroup {
                game: group.game,
                categories,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{Category, GameCategory, General, RailGroup, found_rail, rail};
    use swofty_core::game::GameId;

    const BOTH: [GameId; 2] = [GameId::F1_25, GameId::Overcooked2];

    fn f1(category: GameCategory) -> Category {
        Category::Game(GameId::F1_25, category)
    }

    fn oc2(category: GameCategory) -> Category {
        Category::Game(GameId::Overcooked2, category)
    }

    #[test]
    fn the_rail_has_general_then_each_offered_game_with_only_its_categories() {
        let groups = rail(&BOTH, true);
        let games: Vec<Option<GameId>> = groups.iter().map(|g| g.game).collect();
        assert_eq!(games, [None, Some(GameId::F1_25), Some(GameId::Overcooked2)]);
        assert_eq!(
            groups[0].categories,
            [
                General::Account,
                General::Privacy,
                General::Notifications,
                General::Appearance,
                General::Storage,
                General::Advanced,
                General::About,
            ]
            .map(Category::General)
        );
        assert_eq!(
            groups[1].categories,
            [
                f1(GameCategory::Game),
                f1(GameCategory::Addons),
                f1(GameCategory::TimeTrial),
                f1(GameCategory::Multiplayer),
            ]
        );
        assert_eq!(groups[2].categories, [oc2(GameCategory::Game)]);
        assert_eq!(groups[0].categories[0], Category::default());
    }

    #[test]
    fn multiplayer_shows_only_to_a_player_who_sees_multiplayer() {
        let groups = rail(&BOTH, false);
        assert!(!groups[1].categories.contains(&f1(GameCategory::Multiplayer)));
        assert_eq!(groups[1].categories.len(), 3);
        assert_eq!(rail(&[GameId::F1_25], true).len(), 2);
    }

    #[test]
    fn opening_settings_in_another_game_moves_to_that_games_category() {
        let groups = rail(&BOTH, true);
        let general = Category::General(General::Storage);
        assert_eq!(general.for_game(GameId::Overcooked2, &groups), general);
        assert_eq!(
            f1(GameCategory::Game).for_game(GameId::Overcooked2, &groups),
            oc2(GameCategory::Game)
        );
        assert_eq!(
            f1(GameCategory::TimeTrial).for_game(GameId::Overcooked2, &groups),
            oc2(GameCategory::Game)
        );
        assert_eq!(
            oc2(GameCategory::Game).for_game(GameId::F1_25, &groups),
            f1(GameCategory::Game)
        );
        assert_eq!(
            f1(GameCategory::Addons).for_game(GameId::F1_25, &groups),
            f1(GameCategory::Addons)
        );
    }

    #[test]
    fn a_category_the_rail_no_longer_has_falls_back_to_the_games_first() {
        let groups = rail(&BOTH, false);
        assert_eq!(
            f1(GameCategory::Multiplayer).for_game(GameId::F1_25, &groups),
            f1(GameCategory::Game)
        );
        let only_f1 = rail(&[GameId::F1_25], true);
        assert_eq!(
            oc2(GameCategory::Game).for_game(GameId::Overcooked2, &only_f1),
            Category::default()
        );
        let empty: [RailGroup; 0] = [];
        assert_eq!(
            f1(GameCategory::Game).for_game(GameId::F1_25, &empty),
            Category::default()
        );
    }

    #[test]
    fn old_deep_links_still_work_and_land_on_f1_25() {
        for (key, category) in [
            ("account", Category::General(General::Account)),
            ("privacy", Category::General(General::Privacy)),
            ("social", Category::General(General::Privacy)),
            ("notifications", Category::General(General::Notifications)),
            ("popups", Category::General(General::Notifications)),
            ("appearance", Category::General(General::Appearance)),
            ("display", Category::General(General::Appearance)),
            ("storage", Category::General(General::Storage)),
            ("advanced", Category::General(General::Advanced)),
            ("about", Category::General(General::About)),
            ("game", f1(GameCategory::Game)),
            ("addons", f1(GameCategory::Addons)),
            ("time-trial", f1(GameCategory::TimeTrial)),
            ("timetrial", f1(GameCategory::TimeTrial)),
            ("multiplayer", f1(GameCategory::Multiplayer)),
        ] {
            assert_eq!(Category::from_key(key), Some(category), "{key}");
            assert!(!Category::names_game(key), "{key}");
        }
        assert_eq!(Category::from_key("general"), None);
        assert_eq!(Category::from_key(""), None);
    }

    #[test]
    fn deep_links_name_a_game_and_its_categories() {
        assert_eq!(Category::from_key("overcooked_2"), Some(oc2(GameCategory::Game)));
        assert_eq!(
            Category::from_key("overcooked_2:game"),
            Some(oc2(GameCategory::Game))
        );
        assert_eq!(Category::from_key("f1_25"), Some(f1(GameCategory::Game)));
        assert_eq!(
            Category::from_key("f1_25:time-trial"),
            Some(f1(GameCategory::TimeTrial))
        );
        assert_eq!(Category::from_key("overcooked_2:time-trial"), None);
        assert_eq!(Category::from_key("overcooked_2:nothing"), None);
        assert_eq!(Category::from_key("minecraft:game"), None);
        assert!(Category::names_game("overcooked_2"));
        assert!(Category::names_game("f1_25:addons"));
        for group in rail(&BOTH, true) {
            for category in group.categories {
                assert_eq!(
                    Category::from_key(&category.key()),
                    Some(category),
                    "{category:?}"
                );
            }
        }
    }

    #[test]
    fn a_search_keeps_only_the_groups_and_categories_with_matches() {
        let groups = rail(&BOTH, true);
        let found = [(f1(GameCategory::Game), 1), (oc2(GameCategory::Game), 3)];
        assert_eq!(
            found_rail(&groups, &found),
            [
                RailGroup {
                    game: Some(GameId::F1_25),
                    categories: vec![f1(GameCategory::Game)],
                },
                RailGroup {
                    game: Some(GameId::Overcooked2),
                    categories: vec![oc2(GameCategory::Game)],
                },
            ]
        );
        let general = [(Category::General(General::Storage), 2)];
        let only = found_rail(&groups, &general);
        assert_eq!(only.len(), 1);
        assert_eq!(only[0].game, None);
        assert!(found_rail(&groups, &[]).is_empty());
    }

    #[test]
    fn search_results_name_the_group_and_the_category() {
        assert_eq!(
            Category::General(General::Notifications).full_label(),
            "General · Notifications"
        );
        assert_eq!(f1(GameCategory::Game).full_label(), "F1 25 · Game");
        assert_eq!(oc2(GameCategory::Game).full_label(), "Overcooked 2 · Game");
        assert_eq!(oc2(GameCategory::Game).group(), "Overcooked 2");
    }
}
