mod bar;
mod fit;
mod overflow;
mod popovers;
mod section;
mod social_notices;

use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::game::GameId;
use swofty_core::social::Status;
use swofty_i18n::tr;

use crate::features::browser::{updates_game, updates_line};
use crate::shell::tabs::{ACTIONS, Action, Cursor, Key, Row, Step, Tab, online_pages};
use crate::shell::{Page, Shell};
pub(crate) use fit::{StatusSpot, letters};
pub(crate) use overflow::Link;

pub(crate) use popovers::panel_shadow;
pub(crate) use social_notices::{NoticeTab, answerable};

/// The top bar's and the section bar's heights, in layout units.
pub(crate) const ACTION_HEIGHT: f32 = 48.;
pub(crate) const BAR_HEIGHT: f32 = 72.;
pub(crate) const SUB_HEIGHT: f32 = 60.;
pub(crate) const SUB_HEIGHT_TALL: f32 = 92.;

/// The ids the bar's controls record where they are under, for their panels to hang from.
pub(crate) const ANCHOR_NOTICES: &str = "anchor-notices";
pub(crate) const ANCHOR_ACCOUNT: &str = "anchor-account";
pub(crate) const ANCHOR_GAME: &str = "anchor-game";
pub(crate) const ANCHOR_PROFILES: &str = "anchor-profiles";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Popover {
    Notices,
    Account,
    /// The game switcher under the launch control.
    Game,
    /// The Library's profile picker, under its button at the section bar's left.
    Profiles,
}

pub(crate) struct Notice {
    pub icon: IconName,
    pub text: String,
    pub to: Option<NoticeTo>,
}

/// Where a launcher notice in the bell leads.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum NoticeTo {
    /// The addons with updates in this game's Library.
    Updates(GameId),
}

/// The section bar's views: the centre of the bar under the Library, Discover and staff's Multiplayer.
pub(crate) struct SubNav {
    pub links: Vec<Link>,
}

impl SubNav {
    fn flat(&self) -> Vec<Link> {
        self.links.clone()
    }
}

/// What the account chip says under the name: the activity while online and doing something, else the status.
pub(crate) fn status_words(status: Status, activity: Option<String>) -> String {
    match status {
        Status::Online => activity
            .filter(|a| !a.trim().is_empty())
            .unwrap_or_else(|| tr("Online").to_owned()),
        Status::Away => tr("Away").to_owned(),
        Status::Dnd => tr("Do not disturb").to_owned(),
        Status::Invisible => tr("Invisible").to_owned(),
        Status::Offline => tr("Offline").to_owned(),
    }
}

/// The colour of a presence dot, and whether it is drawn as a hollow ring.
pub(crate) fn status_tone(status: Status, p: &crate::ui::theme::Palette) -> (Hsla, bool) {
    match status {
        Status::Online => (p.success, false),
        Status::Away => (p.warning, false),
        Status::Dnd => (p.error, false),
        Status::Invisible | Status::Offline => (p.text_placeholder, true),
    }
}

/// A presence dot `size` across in a 2 px ring of `ring`, the colour of what it sits on.
pub(crate) fn presence_dot(status: Status, size: f32, ring: Hsla, p: crate::ui::theme::Palette) -> Div {
    use crate::ui::scale::fixed;
    let (tone, hollow) = status_tone(status, &p);
    div()
        .size(fixed(size + 4.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(ring)
        .child(div().size(fixed(size)).rounded_full().map(|d| {
            if hollow {
                d.border_2().border_color(tone)
            } else {
                d.bg(tone)
            }
        }))
}

impl Shell {
    /// The line under the player's name in the account chip.
    pub(crate) fn account_status(&self) -> String {
        status_words(self.social.my_status(), self.social.my_activity_text())
    }

    /// The count on the bell: unread social notifications and the launcher's new notices.
    pub(crate) fn bell_count(&self, cx: &App) -> usize {
        let social = if self.signed_in() {
            self.social.notifications().iter().filter(|n| !n.read).count()
        } else {
            0
        };
        social + self.notices().len() + cx.global::<crate::shell::notices::Notices>().unread()
    }

    /// Whether someone is signed in, the debug stand-in included.
    pub(crate) fn signed_in(&self) -> bool {
        self.account.display_name().is_some()
    }

    /// Whether the Multiplayer tab opens its rooms: F1 25's need the server's beta access, and F1 Manager 2024's page
    /// opens for anyone signed in and says itself when the server refuses the account.
    pub(crate) fn nav_mp(&self) -> bool {
        if self.games.active == GameId::F1Manager24 {
            return self.signed_in();
        }
        self.account.allowed() || (cfg!(debug_assertions) && std::env::var_os("SWOFTY_FAKE_MP").is_some())
    }

    /// Whether the server granted the signed-in account access to Co-op rooms.
    pub(crate) fn nav_coop(&self) -> bool {
        self.account.coop() || (cfg!(debug_assertions) && std::env::var_os("SWOFTY_FAKE_COOP").is_some())
    }

    pub(crate) fn tab_home(&self, tab: Tab) -> Page {
        tab.home_with(self.nav_mp())
    }

    /// Opens `tab`: the page it was left on when it is the current tab, else its home. A tab of the right-hand
    /// group opens the log in sheet while signed out.
    pub(crate) fn open_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        if tab.needs_session() && !self.signed_in() {
            self.open_login_sheet(cx);
            return;
        }
        let page = match self.navigation.page {
            Page::Profile if self.profile_origin_tab() == Some(tab) => self.navigation.profile_from,
            Page::Profile => self.tab_home(tab),
            page if self.current_tab() == Some(tab) => page,
            _ => self.tab_home(tab),
        };
        self.open_page(page, cx);
    }

    pub(crate) fn sub_nav(&self, _layout_width: f32) -> Option<SubNav> {
        let game = self.games.active;
        let links = match self.current_tab()? {
            Tab::Library => vec![
                Link::new(Page::Addons, Some(self.library_count())),
                Link::new(Page::Shaders, None),
                Link::new(Page::Careers, None),
                Link::new(
                    Page::LibraryTools,
                    Some(self.addon_page_links().len()).filter(|n| *n > 0),
                ),
            ],
            Tab::Discover => vec![
                Link::new(Page::Browser, None),
                Link::new(Page::Modpacks, None),
                Link::new(Page::Setups, None),
            ],
            Tab::Multiplayer if self.tt_admin() && self.games.side().is_none() => {
                online_pages(self.nav_mp(), true)
                    .into_iter()
                    .map(|page| match page {
                        Page::Multiplayer => Link::named(page, self.rooms_tab_label()),
                        page => Link::new(page, None),
                    })
                    .collect()
            }
            _ => return None,
        };
        let links: Vec<Link> = links
            .into_iter()
            .filter(|l| crate::shell::games::has_page(game, l.page))
            .collect();
        (!links.is_empty()).then_some(SubNav { links })
    }

    /// The count beside Addons: the addons the Library lists for the game.
    fn library_count(&self) -> usize {
        self.lib().listed().count()
    }

    /// Whether `link` is the view open: the Library's Tools is lit on every tool page it lists.
    pub(crate) fn link_open(&self, link: Page) -> bool {
        let page = self.navigation.page;
        page == link
            || (link == Page::LibraryTools
                && matches!(
                    page,
                    Page::Tools | Page::Importer | Page::Database | Page::Section(_)
                ))
    }

    /// Every tool page of the game: the importer, the DB Editor and the addon sections, in the order they were linked.
    pub(crate) fn addon_page_links(&self) -> Vec<Link> {
        let mut links = Vec::new();
        let mut importer = false;
        // The Simplified Importer and the DB Editor are F1 25's own.
        let f1 = self.games.side().is_none();
        for (i, s) in self.lib().sections.iter().enumerate() {
            if !s.is_simplified() || s.is_importer_tracks() {
                continue;
            }
            if s.is_importer() {
                importer = true;
                links.push(Link::new(Page::Importer, None));
                continue;
            }
            links.push(Link {
                page: Page::Section(i),
                label: s.spec.title.clone().into(),
                count: None,
            });
        }
        if f1 {
            if !importer {
                links.push(Link::new(Page::Importer, None));
            }
            links.push(Link::new(
                Page::Database,
                Some(self.db_count()).filter(|n| *n > 0),
            ));
        }
        for (i, s) in self.lib().sections.iter().enumerate() {
            if s.is_simplified() {
                continue;
            }
            links.push(Link {
                page: Page::Section(i),
                label: s.spec.title.clone().into(),
                count: None,
            });
        }
        links
    }

    pub(crate) fn notices(&self) -> Vec<Notice> {
        let mut out: Vec<Notice> = self
            .launcher_notices()
            .into_iter()
            .map(|text| Notice {
                icon: IconName::CircleArrowUp,
                text,
                to: None,
            })
            .collect();
        let by_game = self.updates_by_game();
        let shown = self.games.active;
        if let (Some(text), Some(game)) = (updates_line(&by_game, shown), updates_game(&by_game, shown)) {
            out.push(Notice {
                icon: IconName::Download,
                text,
                to: Some(NoticeTo::Updates(game)),
            });
        }
        out
    }

    pub(crate) fn open_popover(&mut self, which: Popover, cx: &mut Context<Self>) {
        self.navigation.popover = (self.navigation.popover != Some(which)).then_some(which);
        if self.navigation.popover == Some(Popover::Notices) {
            cx.update_global(|n: &mut crate::shell::notices::Notices, _| {
                n.mark_read();
                n.dismiss_popups();
            });
        }
        cx.notify();
    }

    pub(crate) fn nav_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.reset_scale_key(ev, window, cx) {
            cx.stop_propagation();
            return;
        }
        if matches!(self.navigation.page, Page::Browser | Page::Modpacks) && self.discover_key(ev, window, cx)
        {
            cx.stop_propagation();
            return;
        }
        let key = ev.keystroke.key.as_str();
        let plain = !ev.keystroke.modifiers.control && !ev.keystroke.modifiers.platform;
        if key == "escape" && self.navigation.page == Page::Addons && cx.stop_active_drag(window) {
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if key == "escape" && self.navigation.page == Page::Addons && self.addons.clear_selection() {
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if key == "escape" && self.overlays.login_sheet {
            self.close_login_sheet(cx);
            cx.stop_propagation();
            return;
        }
        if key == "escape" && self.overlays.email_login.is_some() {
            self.close_email_login(cx);
            cx.stop_propagation();
            return;
        }
        if key == "escape" && self.navigation.popover.is_some() {
            self.navigation.popover = None;
            cx.notify();
            return;
        }
        let m = ev.keystroke.modifiers;
        let back = match key {
            "escape" => !m.modified() && self.root_focus.is_focused(window),
            "left" => m == Modifiers::alt(),
            _ => false,
        };
        if back && self.navigation.cursor.is_none() && self.page_back(cx) {
            cx.stop_propagation();
            return;
        }
        if key == "z"
            && m == Modifiers::secondary_key(cx)
            && self.navigation.page == Page::SaveEditor
            && self.root_focus.is_focused(window)
        {
            self.career_undo(cx);
            cx.stop_propagation();
            return;
        }
        if self.navigation.cursor.is_none()
            && self.navigation.page == Page::Online
            && self.root_focus.is_focused(window)
            && plain
            && (matches!(key, "down" | "right" | "enter" | "escape" | "backspace")
                || (matches!(key, "up" | "left") && self.online.has_cursor()))
            && crate::features::online::Online::key(self, key, cx)
        {
            cx.stop_propagation();
            return;
        }
        let Some(mut cursor) = self.navigation.cursor else {
            let wanted = key == "up"
                && plain
                && (self.scaling.mode.is_some_and(|m| m.is_tv()) || ev.keystroke.modifiers.alt);
            if wanted && self.root_focus.is_focused(window) {
                self.navigation.cursor = Some(Cursor::in_tabs(&self.nav_tabs(), self.current_tab()));
                cx.stop_propagation();
                cx.notify();
            }
            return;
        };
        let links = self
            .sub_nav(self.layout.window_width)
            .map(|s| s.flat())
            .unwrap_or_default();
        let moved = match key {
            "left" => Some(Key::Left),
            "right" => Some(Key::Right),
            "up" => Some(Key::Up),
            "down" => Some(Key::Down),
            _ => None,
        };
        cx.stop_propagation();
        if let Some(k) = moved {
            if cursor.apply(k, self.nav_tabs().len() + ACTIONS, links.len()) == Step::IntoPage {
                self.navigation.cursor = None;
                self.navigation.popover = None;
                window.focus(&self.root_focus, cx);
            } else {
                self.navigation.cursor = Some(cursor);
            }
        } else if key == "enter" || key == "space" {
            match cursor.row {
                Row::Tabs if cursor.col < self.nav_tabs().len() => {
                    let tab = self.nav_tabs()[cursor.col];
                    self.open_tab(tab, cx);
                }
                Row::Tabs => match Action::ALL[cursor.col - self.nav_tabs().len()] {
                    Action::Notifications => self.open_popover(Popover::Notices, cx),
                    Action::Settings => self.open_page(Page::Settings, cx),
                    Action::Account => {
                        if self.signed_in() {
                            self.open_popover(Popover::Account, cx);
                        } else {
                            self.open_login_sheet(cx);
                        }
                    }
                },
                Row::Links => {
                    if let Some(l) = links.get(cursor.col) {
                        self.open_page(l.page, cx);
                    }
                }
            }
        } else if key == "escape" {
            self.navigation.cursor = None;
            window.focus(&self.root_focus, cx);
        }
        cx.notify();
    }
}
