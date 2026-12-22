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
    /// F1 Manager 2024's DB Editor for its career saves, right of Library.
    SaveEditor,
    Store,
    TimeTrial,
    Multiplayer,
    Coop,
    Friends,
}

impl Tab {
    pub const ALL: [Tab; 8] = [
        Tab::Home,
        Tab::Library,
        Tab::Discover,
        Tab::Store,
        Tab::TimeTrial,
        Tab::Multiplayer,
        Tab::Coop,
        Tab::Friends,
    ];

    #[cfg(test)]
    pub const WITH_TOOLS: [Tab; 9] = [
        Tab::Home,
        Tab::Library,
        Tab::Discover,
        Tab::Tools,
        Tab::Store,
        Tab::TimeTrial,
        Tab::Multiplayer,
        Tab::Coop,
        Tab::Friends,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Home => tr("Home"),
            Self::Library => tr("Library"),
            Self::Discover => tr("Discover"),
            Self::Tools => tr("Tools"),
            Self::Levels => tr("Levels"),
            Self::SaveEditor => tr("DB Editor"),
            Self::Store => tr("Donate"),
            Self::TimeTrial => tr("Time Trial"),
            Self::Multiplayer => tr("Multiplayer"),
            Self::Coop => tr("Co-op"),
            Self::Friends => tr("Friends"),
        }
    }

    pub fn icon(self) -> IconName {
        match self {
            Self::Home => IconName::House,
            Self::Library => IconName::Puzzle,
            Self::Discover => IconName::Compass,
            Self::Tools => IconName::Wrench,
            Self::Levels => IconName::ChefHat,
            Self::SaveEditor => IconName::Database,
            Self::Store => IconName::Store,
            Self::TimeTrial => IconName::Timer,
            Self::Multiplayer => IconName::Flag,
            Self::Coop => IconName::Handshake,
            Self::Friends => IconName::Users,
        }
    }

    pub fn tint(self, p: &crate::ui::theme::Palette) -> gpui_kit::Hsla {
        match self {
            Self::Home => p.tab_home,
            Self::Library => p.tab_library,
            Self::Discover | Self::Tools => p.tab_discover,
            Self::Levels => p.tab_levels,
            Self::SaveEditor => p.tab_editor,
            Self::Store => p.tab_store,
            Self::TimeTrial => p.tab_trial,
            Self::Multiplayer => p.tab_multiplayer,
            Self::Coop => p.tab_coop,
            Self::Friends => p.tab_friends,
        }
    }

    /// Whether the tab is in the bar's right-hand group: Time Trial, Multiplayer, Co-op and Friends.
    #[cfg(test)]
    pub fn online(self) -> bool {
        self == Self::TimeTrial || self.needs_session()
    }

    /// Whether the tab needs a session, which locks it signed out: Multiplayer, Co-op and Friends.
    pub fn needs_session(self) -> bool {
        matches!(self, Self::Multiplayer | Self::Coop | Self::Friends)
    }

    pub fn home(self) -> Page {
        match self {
            Self::Home => Page::News,
            Self::Library => Page::Addons,
            Self::Discover => Page::Browser,
            Self::Tools => Page::Tools,
            Self::Levels => Page::Levels,
            Self::SaveEditor => Page::SaveEditor,
            Self::Store => Page::Store,
            Self::TimeTrial => Page::Online,
            Self::Multiplayer => Page::Multiplayer,
            Self::Coop => Page::Coop,
            Self::Friends => Page::Friends,
        }
    }

    /// The page a click on the tab opens: Rooms for the Multiplayer tab with access to the rooms, else Time Trial,
    /// and home() for every other tab.
    pub fn home_with(self, access: bool) -> Page {
        match self {
            Self::Multiplayer if !access => Page::Online,
            tab => tab.home(),
        }
    }
}

/// Where the right-hand group starts in `tabs`, the place of the rule between the two groups.
#[cfg(test)]
pub fn group_split(tabs: &[Tab]) -> Option<usize> {
    tabs.iter().position(|t| t.online()).filter(|at| *at > 0)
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
            Self::SaveEditor => Some(Tab::SaveEditor),
            Self::Online => Some(Tab::TimeTrial),
            Self::Multiplayer | Self::Moderation => Some(Tab::Multiplayer),
            Self::Coop => Some(Tab::Coop),
            Self::Friends => Some(Tab::Friends),
            Self::Store => Some(Tab::Store),
            Self::Settings | Self::Profile => None,
            Self::Tools => Some(Tab::Tools),
            Self::Addons
            | Self::Shaders
            | Self::Downloads
            | Self::Importer
            | Self::LibraryTools
            | Self::Careers
            | Self::Database
            | Self::Section(_) => Some(Tab::Library),
        }
    }

    /// Whether the page needs a session: every page of the Multiplayer, Co-op and Friends tabs.
    pub fn needs_session(self) -> bool {
        self.tab().is_some_and(Tab::needs_session)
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
            Self::Multiplayer => tr("Rooms"),
            _ => self.nav_label(),
        }
    }
}

/// The pages with a trail bar: Time Trial, Rooms and Co-op.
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

/// The pages under the Multiplayer tab: Rooms with access to them, and Moderation for staff.
pub fn online_pages(access: bool, admin: bool) -> Vec<Page> {
    let mut pages = Vec::new();
    if access {
        pages.push(Page::Multiplayer);
    }
    if admin {
        pages.push(Page::Moderation);
    }
    pages
}

/// Where `page` stands for a player who is `signed_in`, with `access` to the rooms or without: the pages of the
/// Multiplayer, Co-op and Friends tabs need a session, so signed out they land on Home (Time Trial doesn't), and
/// Rooms without access lands on Time Trial. The Co-op page stays for everyone signed in and says when Co-op isn't on for them.
pub fn after_access(signed_in: bool, access: bool, page: Page) -> Page {
    match page {
        page if !signed_in && page.needs_session() => Page::News,
        Page::Multiplayer if !access => Page::Online,
        page => page,
    }
}

/// The page a room's page lives under: Co-op for a co-op room and Rooms for a race room. A player who can open
/// only one of the two has the room there, so a room always has one page and never two.
pub fn room_home(coop_room: bool, access: bool, coop: bool) -> Page {
    match (coop_room, access, coop) {
        (true, _, true) | (false, false, true) => Page::Coop,
        _ => Page::Multiplayer,
    }
}

/// The Rooms page's name with what is going on there: the player's room, or how many rooms are open once the
/// list has loaded.
pub fn rooms_label(in_room: bool, open: Option<usize>) -> String {
    match (in_room, open) {
        (true, _) => tr("Rooms \u{b7} in a room").to_owned(),
        (false, Some(count)) => trf!("Rooms \u{b7} {count} open", count = count),
        (false, None) => tr("Rooms").to_owned(),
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
        assert_eq!(Page::Online.tab(), Some(Tab::TimeTrial));
        assert_eq!(Page::Multiplayer.tab(), Some(Tab::Multiplayer));
        assert_eq!(Page::Moderation.tab(), Some(Tab::Multiplayer));
        assert_eq!(Page::Coop.tab(), Some(Tab::Coop));
        assert_eq!(Page::Friends.tab(), Some(Tab::Friends));
        assert_eq!(Page::Settings.tab(), None);
        assert_eq!(
            Page::Profile.tab(),
            None,
            "a profile keeps the tab it was opened from"
        );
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
        assert_eq!(
            &Tab::WITH_TOOLS[2..6],
            &[Tab::Discover, Tab::Tools, Tab::Store, Tab::TimeTrial]
        );
    }

    #[test]
    fn the_bar_has_two_groups_with_the_online_tabs_on_the_right() {
        let labels: Vec<&str> = Tab::ALL.iter().map(|t| t.label()).collect();
        assert_eq!(&labels[..4], ["Home", "Library", "Discover", "Donate"]);
        assert_eq!(&labels[4..], ["Time Trial", "Multiplayer", "Co-op", "Friends"]);
        assert_eq!(group_split(&Tab::ALL), Some(4));
        assert_eq!(group_split(&Tab::WITH_TOOLS), Some(5));
        assert_eq!(
            group_split(&[Tab::Home, Tab::Library, Tab::Discover, Tab::Levels, Tab::Store]),
            None,
            "a game without the online tabs has no rule"
        );
        for (i, tab) in Tab::ALL.iter().enumerate() {
            assert_eq!(tab.online(), i >= 4);
            assert_eq!(tab.needs_session(), i >= 5, "Time Trial works signed out");
        }
    }

    #[test]
    fn the_online_tabs_have_their_own_tints() {
        let p = crate::ui::theme::Palette::dark();
        assert_eq!(Tab::TimeTrial.tint(&p), p.tab_trial);
        assert_eq!(Tab::Multiplayer.tint(&p), p.tab_multiplayer);
        assert_ne!(Tab::Coop.tint(&p), Tab::Friends.tint(&p));
        assert_ne!(Tab::Coop.tint(&p), Tab::Multiplayer.tint(&p));
    }

    #[test]
    fn multiplayer_opens_rooms_with_access_and_time_trial_without() {
        assert!(Tab::Multiplayer.home_with(true) == Page::Multiplayer);
        assert!(Tab::Multiplayer.home_with(false) == Page::Online);
        assert!(Tab::TimeTrial.home_with(false) == Page::Online);
        assert!(
            Tab::Coop.home_with(false) == Page::Coop,
            "Co-op always opens its own page"
        );
        assert!(Tab::Friends.home_with(false) == Page::Friends);
        for tab in Tab::ALL {
            assert_eq!(tab.home_with(true).tab(), Some(tab));
            if tab != Tab::Multiplayer {
                assert!(tab.home_with(false) == tab.home());
                assert!(tab.home_with(true) == tab.home());
            }
        }
    }

    #[test]
    fn the_multiplayer_tab_has_rooms_and_moderation_for_staff() {
        assert!(online_pages(true, false) == vec![Page::Multiplayer]);
        assert!(online_pages(true, true) == vec![Page::Multiplayer, Page::Moderation]);
        assert!(online_pages(false, true) == vec![Page::Moderation]);
        for (access, admin) in [(false, false), (true, false), (true, true)] {
            let pages = online_pages(access, admin);
            assert!(!pages.contains(&Page::Coop), "Co-op is a tab of its own");
            assert!(!pages.contains(&Page::Online), "and so is Time Trial");
        }
        assert_eq!(Page::Multiplayer.sub_label(), "Rooms");
        assert!(OnlineTab::Coop.page() == Page::Coop);
        assert!(OnlineTab::TimeTrial.page() == Page::Online);
    }

    #[test]
    fn signed_out_the_session_pages_land_on_home_and_time_trial_stays_open() {
        for page in [Page::Multiplayer, Page::Moderation, Page::Coop, Page::Friends] {
            assert!(page.needs_session());
            assert!(after_access(false, true, page) == Page::News);
            assert!(after_access(false, false, page) == Page::News);
        }
        for page in [
            Page::News,
            Page::Browser,
            Page::Addons,
            Page::Store,
            Page::Settings,
            Page::Profile,
            Page::Online,
        ] {
            assert!(!page.needs_session());
            assert!(after_access(false, false, page) == page);
        }
    }

    #[test]
    fn rooms_without_access_land_on_time_trial_and_co_op_always_stays() {
        assert!(after_access(true, false, Page::Multiplayer) == Page::Online);
        assert!(after_access(true, false, Page::Online) == Page::Online);
        assert!(after_access(true, false, Page::Moderation) == Page::Moderation);
        assert!(after_access(true, true, Page::Multiplayer) == Page::Multiplayer);
        assert!(after_access(true, false, Page::Coop) == Page::Coop);
        assert!(after_access(true, false, Page::Friends) == Page::Friends);
        assert!(after_access(true, false, Page::News) == Page::News);
    }

    #[test]
    fn a_rooms_page_lives_under_co_op_or_rooms_by_its_mode() {
        assert!(room_home(true, true, true) == Page::Coop);
        assert!(room_home(false, true, true) == Page::Multiplayer);
        assert!(
            room_home(true, true, false) == Page::Multiplayer,
            "a co-op room joined by its code without Multiplayer Access still has a page"
        );
        assert!(
            room_home(false, false, true) == Page::Coop,
            "and a race room without the Rooms page"
        );
        assert!(room_home(true, false, true) == Page::Coop);
        assert!(room_home(false, true, false) == Page::Multiplayer);
    }

    #[test]
    fn the_rooms_page_names_what_is_going_on_there() {
        assert_eq!(rooms_label(false, None), "Rooms");
        assert_eq!(rooms_label(false, Some(3)), "Rooms \u{b7} 3 open");
        assert_eq!(rooms_label(true, Some(3)), "Rooms \u{b7} in a room");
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
    fn the_bar_reaches_the_actions_after_the_tabs_and_the_rule_is_no_stop() {
        let mut c = Cursor::on_tab(Some(Tab::Store));
        c.apply(Key::Right, TOP, 0);
        assert_eq!(
            Tab::ALL[c.col],
            Tab::TimeTrial,
            "right of Donate is Time Trial, past the rule"
        );
        for _ in 0..4 {
            c.apply(Key::Right, TOP, 0);
        }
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
