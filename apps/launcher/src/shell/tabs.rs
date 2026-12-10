use gpui_kit::assets::IconName;
use swofty_i18n::{tr, trf};

use super::Page;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Home,
    Library,
    Discover,
    Tools,
    /// The custom levels of a game that has them; not one of F1 25's tabs.
    Levels,
    Online,
    Store,
}

impl Tab {
    pub const ALL: [Tab; 5] = [Tab::Home, Tab::Library, Tab::Discover, Tab::Online, Tab::Store];

    pub const WITH_TOOLS: [Tab; 6] = [
        Tab::Home,
        Tab::Library,
        Tab::Discover,
        Tab::Tools,
        Tab::Online,
        Tab::Store,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Home => tr("Home"),
            Self::Library => tr("Library"),
            Self::Discover => tr("Discover"),
            Self::Tools => tr("Tools"),
            Self::Levels => tr("Levels"),
            Self::Online => tr("Online"),
            Self::Store => tr("Donate"),
        }
    }

    pub fn icon(self) -> IconName {
        match self {
            Self::Home => IconName::Newspaper,
            Self::Library => IconName::Puzzle,
            Self::Discover => IconName::PackageSearch,
            Self::Tools => IconName::Wrench,
            Self::Levels => IconName::ChefHat,
            Self::Online => IconName::Trophy,
            Self::Store => IconName::Heart,
        }
    }

    pub fn tint(self, p: &crate::ui::theme::Palette) -> gpui_kit::Hsla {
        match self {
            Self::Home => p.tab_home,
            Self::Library => p.tab_library,
            Self::Discover | Self::Tools => p.tab_discover,
            Self::Levels => p.tab_levels,
            Self::Online => p.tab_trial,
            Self::Store => p.tab_store,
        }
    }

    pub fn home(self) -> Page {
        match self {
            Self::Home => Page::News,
            Self::Library => Page::Addons,
            Self::Discover => Page::Browser,
            Self::Tools => Page::Tools,
            Self::Levels => Page::Levels,
            Self::Online => Page::Online,
            Self::Store => Page::Store,
        }
    }

    /// The page a click on the tab opens: Multiplayer for the Online tab with access to the rooms, else home().
    pub fn home_with(self, access: bool) -> Page {
        match self {
            Self::Online if access => Page::Multiplayer,
            tab => tab.home(),
        }
    }
}

pub const ACTIONS: usize = 3;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Notifications,
    Settings,
    Account,
}

impl Action {
    pub const ALL: [Action; ACTIONS] = [Action::Notifications, Action::Settings, Action::Account];
}

impl Page {
    pub fn tab(self) -> Option<Tab> {
        match self {
            Self::News => Some(Tab::Home),
            Self::Browser | Self::Modpacks => Some(Tab::Discover),
            Self::Levels => Some(Tab::Levels),
            Self::Online | Self::Multiplayer | Self::Coop | Self::Moderation => Some(Tab::Online),
            Self::Store => Some(Tab::Store),
            Self::Settings => None,
            Self::Tools => Some(Tab::Tools),
            Self::Addons
            | Self::Shaders
            | Self::Downloads
            | Self::Importer
            | Self::Careers
            | Self::Database
            | Self::Section(_) => Some(Tab::Library),
        }
    }

    pub fn tab_with_tools(self, installed: bool) -> Option<Tab> {
        match self {
            Self::Tools if !installed => Some(Tab::Discover),
            page => page.tab(),
        }
    }

    pub fn sub_label(self) -> &'static str {
        match self {
            Self::Addons => tr("Addons"),
            Self::Browser => tr("Browser"),
            Self::Online => tr("Time Trial"),
            _ => self.nav_label(),
        }
    }
}

/// The pages of the Online tab with a trail bar: Time Trial, and Multiplayer and Co-op for a player with access
/// to them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OnlineTab {
    Multiplayer,
    Coop,
    TimeTrial,
}

impl OnlineTab {
    /// The page the tab is.
    pub fn page(self) -> Page {
        match self {
            Self::Multiplayer => Page::Multiplayer,
            Self::Coop => Page::Coop,
            Self::TimeTrial => Page::Online,
        }
    }
}

/// The pages under the Online tab: Multiplayer first with access to the rooms, Co-op after it with access to
/// that, then Time Trial, and Moderation for a Time Trial admin.
pub fn online_pages(access: bool, coop: bool, admin: bool) -> Vec<Page> {
    let mut pages = Vec::new();
    if access {
        pages.push(Page::Multiplayer);
    }
    if coop {
        pages.push(Page::Coop);
    }
    pages.push(Page::Online);
    if admin {
        pages.push(Page::Moderation);
    }
    pages
}

/// Where the Online tab stands once access to the rooms or to Co-op is given or taken away: off the page that
/// went with it.
pub fn after_access(access: bool, coop: bool, page: Page) -> Page {
    match page {
        Page::Multiplayer if !access => Page::Online,
        Page::Coop if !coop => Page::Online,
        page => page,
    }
}

/// The Online page a room's page lives under: Co-op for a co-op room and Multiplayer for a race room. A player
/// who can open only one of the two has the room there, so a room always has one page and never two.
pub fn room_home(coop_room: bool, access: bool, coop: bool) -> Page {
    match (coop_room, access, coop) {
        (true, _, true) | (false, false, true) => Page::Coop,
        _ => Page::Multiplayer,
    }
}

/// The Multiplayer page's name with what is going on there: the player's room, or how many rooms are open once
/// the list has loaded.
pub fn rooms_label(in_room: bool, open: Option<usize>) -> String {
    match (in_room, open) {
        (true, _) => tr("Multiplayer \u{b7} in a room").to_owned(),
        (false, Some(count)) => trf!("Multiplayer \u{b7} {count} open", count = count),
        (false, None) => tr("Multiplayer").to_owned(),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Row {
    Tabs,
    Links,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Key {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    Stay,
    IntoPage,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Cursor {
    pub row: Row,
    pub col: usize,
}

impl Cursor {
    #[cfg(test)]
    pub fn on_tab(tab: Option<Tab>) -> Self {
        Self::in_tabs(&Tab::ALL, tab)
    }

    /// On `tab` in the bar that shows `tabs`.
    pub fn in_tabs(tabs: &[Tab], tab: Option<Tab>) -> Self {
        let col = tab.and_then(|t| tabs.iter().position(|x| *x == t)).unwrap_or(0);
        Self { row: Row::Tabs, col }
    }

    pub fn apply(&mut self, key: Key, tabs: usize, links: usize) -> Step {
        let len = match self.row {
            Row::Tabs => tabs,
            Row::Links => links,
        };
        match key {
            Key::Left => self.col = self.col.saturating_sub(1),
            Key::Right => self.col = (self.col + 1).min(len.saturating_sub(1)),
            Key::Up => {
                if self.row == Row::Links {
                    self.row = Row::Tabs;
                    self.col = self.col.min(tabs.saturating_sub(1));
                }
            }
            Key::Down => match self.row {
                Row::Tabs if links > 0 => {
                    self.row = Row::Links;
                    self.col = 0;
                }
                _ => return Step::IntoPage,
            },
        }
        Step::Stay
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOP: usize = Tab::ALL.len() + ACTIONS;

    #[test]
    fn every_page_has_a_tab_or_the_cog() {
        assert_eq!(Page::Browser.tab(), Some(Tab::Discover));
        assert_eq!(Page::Shaders.tab(), Some(Tab::Library));
        assert_eq!(Page::Section(3).tab(), Some(Tab::Library));
        assert_eq!(Page::Multiplayer.tab(), Some(Tab::Online));
        assert_eq!(Page::Moderation.tab(), Some(Tab::Online));
        assert_eq!(Page::Settings.tab(), None);
        assert_eq!(Page::Tools.tab(), Some(Tab::Tools));
        for tab in Tab::ALL {
            assert_eq!(tab.home().tab(), Some(tab));
        }
        assert_eq!(Page::Levels.tab(), Some(Tab::Levels));
        assert!(Tab::Levels.home() == Page::Levels);
        assert!(!Tab::ALL.contains(&Tab::Levels), "F1 25 has no Levels tab");
    }

    #[test]
    fn tools_keeps_its_page_when_the_first_or_last_install_changes_its_tab() {
        assert_eq!(Page::Tools.tab_with_tools(false), Some(Tab::Discover));
        assert_eq!(Page::Tools.tab_with_tools(true), Some(Tab::Tools));
        assert_eq!(Page::Modpacks.tab_with_tools(true), Some(Tab::Discover));
        assert!(Tab::Tools.home() == Page::Tools);
        assert!(!Tab::ALL.contains(&Tab::Tools));
        assert_eq!(&Tab::WITH_TOOLS[2..4], &[Tab::Discover, Tab::Tools]);
    }

    #[test]
    fn the_tabs_never_name_the_gated_page() {
        let labels: Vec<&str> = Tab::ALL.iter().map(|t| t.label()).collect();
        assert_eq!(labels, ["Home", "Library", "Discover", "Online", "Donate"]);
        assert!(labels.iter().all(|l| !l.to_lowercase().contains("multiplayer")));
    }

    #[test]
    fn online_opens_multiplayer_with_access_and_time_trial_without() {
        assert!(Tab::Online.home_with(true) == Page::Multiplayer);
        assert!(Tab::Online.home_with(false) == Page::Online);
        for tab in Tab::ALL {
            assert_eq!(tab.home_with(true).tab(), Some(tab));
            if tab != Tab::Online {
                assert!(tab.home_with(true) == tab.home());
            }
        }
    }

    #[test]
    fn multiplayer_is_the_first_online_page_with_access() {
        assert!(online_pages(false, false, false) == vec![Page::Online]);
        assert!(online_pages(false, false, true) == vec![Page::Online, Page::Moderation]);
        assert!(online_pages(true, false, false) == vec![Page::Multiplayer, Page::Online]);
        assert!(online_pages(true, false, true) == vec![Page::Multiplayer, Page::Online, Page::Moderation]);
    }

    #[test]
    fn co_op_comes_after_multiplayer_and_only_with_its_own_access() {
        assert!(online_pages(true, true, false) == vec![Page::Multiplayer, Page::Coop, Page::Online]);
        assert!(online_pages(false, true, false) == vec![Page::Coop, Page::Online]);
        assert!(
            online_pages(true, true, true)
                == vec![Page::Multiplayer, Page::Coop, Page::Online, Page::Moderation]
        );
        for admin in [false, true] {
            assert!(
                !online_pages(true, false, admin).contains(&Page::Coop),
                "access to the rooms alone shows no Co-op page"
            );
        }
        assert_eq!(Page::Coop.tab(), Some(Tab::Online));
        assert_eq!(Page::Coop.sub_label(), "Co-op");
        assert!(OnlineTab::Coop.page() == Page::Coop);
        assert!(
            Tab::Online.home_with(false) == Page::Online,
            "the Online tab opens Time Trial for a player with Co-op alone"
        );
    }

    #[test]
    fn losing_access_leaves_the_multiplayer_page() {
        assert!(after_access(false, false, Page::Multiplayer) == Page::Online);
        assert!(after_access(false, false, Page::Online) == Page::Online);
        assert!(after_access(false, false, Page::News) == Page::News);
        assert!(after_access(false, false, Page::Moderation) == Page::Moderation);
        assert!(after_access(true, false, Page::Multiplayer) == Page::Multiplayer);
        assert!(after_access(true, false, Page::Online) == Page::Online);
    }

    #[test]
    fn losing_co_op_access_leaves_the_co_op_page_and_nothing_else() {
        assert!(after_access(true, false, Page::Coop) == Page::Online);
        assert!(after_access(true, true, Page::Coop) == Page::Coop);
        assert!(after_access(false, true, Page::Coop) == Page::Coop);
        assert!(after_access(false, true, Page::Multiplayer) == Page::Online);
        assert!(after_access(true, false, Page::Multiplayer) == Page::Multiplayer);
    }

    #[test]
    fn a_rooms_page_lives_under_co_op_or_multiplayer_by_its_mode() {
        assert!(room_home(true, true, true) == Page::Coop);
        assert!(room_home(false, true, true) == Page::Multiplayer);
        assert!(
            room_home(true, true, false) == Page::Multiplayer,
            "a co-op room joined by its code without the Co-op page still has a page"
        );
        assert!(
            room_home(false, false, true) == Page::Coop,
            "and a race room without the Multiplayer page"
        );
        assert!(room_home(true, false, true) == Page::Coop);
        assert!(room_home(false, true, false) == Page::Multiplayer);
        for coop_room in [false, true] {
            for (access, coop) in [(true, true), (true, false), (false, true)] {
                let home = room_home(coop_room, access, coop);
                assert!(
                    online_pages(access, coop, false).contains(&home),
                    "the room's page is one the player can open"
                );
            }
        }
    }

    #[test]
    fn the_multiplayer_page_names_what_is_going_on_there() {
        assert_eq!(rooms_label(false, None), "Multiplayer");
        assert_eq!(rooms_label(false, Some(3)), "Multiplayer \u{b7} 3 open");
        assert_eq!(rooms_label(true, Some(3)), "Multiplayer \u{b7} in a room");
    }

    #[test]
    fn left_and_right_stop_at_the_ends() {
        let mut c = Cursor::on_tab(Some(Tab::Home));
        assert_eq!(c.apply(Key::Left, TOP, 0), Step::Stay);
        assert_eq!(c.col, 0);
        for _ in 0..12 {
            c.apply(Key::Right, TOP, 0);
        }
        assert_eq!(c.col, TOP - 1);
    }

    #[test]
    fn the_bar_reaches_the_actions_after_the_tabs() {
        let mut c = Cursor::on_tab(Some(Tab::Store));
        c.apply(Key::Right, TOP, 0);
        assert_eq!(c.col, Tab::ALL.len());
        assert_eq!(Action::ALL[c.col - Tab::ALL.len()], Action::Notifications);
    }

    #[test]
    fn down_goes_to_the_links_then_the_page() {
        let mut c = Cursor::on_tab(Some(Tab::Library));
        assert_eq!(c.apply(Key::Down, TOP, 3), Step::Stay);
        assert_eq!((c.row, c.col), (Row::Links, 0));
        c.apply(Key::Right, TOP, 3);
        assert_eq!(c.apply(Key::Up, TOP, 3), Step::Stay);
        assert_eq!(c.row, Row::Tabs);
        c.apply(Key::Down, TOP, 3);
        assert_eq!(c.apply(Key::Down, TOP, 3), Step::IntoPage);
    }

    #[test]
    fn down_skips_an_empty_link_row() {
        let mut c = Cursor::on_tab(Some(Tab::Home));
        assert_eq!(c.apply(Key::Down, TOP, 0), Step::IntoPage);
    }
}
