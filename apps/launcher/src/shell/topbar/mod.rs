mod bar;
mod fit;
mod overflow;
mod popovers;
mod social_notices;

use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use swofty_core::game::GameId;
use swofty_core::social::Status;
use swofty_i18n::tr;

use crate::features::browser::{updates_game, updates_line};
use crate::shell::tabs::{ACTIONS, Action, Cursor, Key, Row, Step, Tab, online_pages};
use crate::shell::{Page, Shell};
use overflow::{Link, split_overflow};

pub(crate) use social_notices::NoticeTab;

pub(crate) const BAR_HEIGHT: f32 = 68.;
pub(crate) const SUB_HEIGHT: f32 = 40.;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Popover {
    Notices,
    Account,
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

pub(crate) struct SubNav {
    pub split: Option<usize>,
    pub inline: Vec<Link>,
    pub more: Vec<Link>,
}

impl SubNav {
    fn flat(&self) -> Vec<Link> {
        self.inline.iter().chain(&self.more).cloned().collect()
    }
}

fn filled_icon(icon: IconName, cx: &App) -> Option<Arc<[u8]>> {
    type Cache = Mutex<HashMap<String, Option<Arc<[u8]>>>>;
    static CACHE: LazyLock<Cache> = LazyLock::new(Mutex::default);
    let path = icon.path();
    let mut cache = CACHE.lock().ok()?;
    cache
        .entry(path.to_string())
        .or_insert_with(|| {
            let bytes = cx.asset_source().load(&path).ok().flatten()?;
            let text = String::from_utf8_lossy(&bytes)
                .replace("fill=\"none\"", "fill=\"currentColor\" fill-opacity=\"0.45\"");
            Some(Arc::from(text.into_bytes()))
        })
        .clone()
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

    /// Whether the Co-op page offers rooms rather than saying Co-op is rolling out: the server cleared the account
    /// for it.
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

    fn sub_nav_left(&self) -> Pixels {
        crate::ui::scale::px(self.profiles_width())
    }

    pub(crate) fn sub_nav(&self, layout_width: f32) -> Option<SubNav> {
        let tab = self.current_tab();
        let own_store = self.games.side().is_some();
        let (links, fixed) = match tab {
            Some(Tab::Library) if own_store => return None,
            Some(Tab::Library) => {
                let mut links = vec![
                    Link::new(Page::Addons, Some(self.library.listed().count())),
                    Link::new(Page::Shaders, None),
                    Link::new(Page::Careers, None),
                ];
                links.extend(self.addon_page_links());
                (links, 3)
            }
            Some(Tab::Discover) if own_store => return None,
            Some(Tab::Discover | Tab::Tools) => (
                vec![
                    Link::new(Page::Browser, None),
                    Link::new(Page::Modpacks, None),
                    Link::new(Page::Tools, None),
                ],
                3,
            ),
            Some(Tab::Multiplayer) if self.tt_admin() && !own_store => {
                let links: Vec<Link> = online_pages(self.nav_mp(), true)
                    .into_iter()
                    .map(|page| match page {
                        Page::Multiplayer => Link::named(page, self.rooms_tab_label()),
                        page => Link::new(page, None),
                    })
                    .collect();
                let n = links.len();
                (links, n)
            }
            _ => return None,
        };
        let content_width = layout_width - f32::from(self.sub_nav_left());
        let (inline, more) = split_overflow(links, fixed, (content_width - 140.).max(300.));
        let split = (tab == Some(Tab::Library) && inline.len() + more.len() > fixed).then_some(fixed);
        Some(SubNav { split, inline, more })
    }

    fn addon_page_links(&self) -> Vec<Link> {
        let mut links = Vec::new();
        let mut importer = false;
        for (i, s) in self.library.sections.iter().enumerate() {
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
        if !importer {
            links.push(Link::new(Page::Importer, None));
        }
        links.push(Link::new(
            Page::Database,
            Some(self.db_count()).filter(|n| *n > 0),
        ));
        for (i, s) in self.library.sections.iter().enumerate() {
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

    fn open_popover(&mut self, which: Popover, cx: &mut Context<Self>) {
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
        if self.navigation.page == Page::Browser && self.discover_key(ev, window, cx) {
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
                self.navigation.cursor = Some(Cursor::in_tabs(self.game_tabs(), self.current_tab()));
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
            if cursor.apply(k, self.game_tabs().len() + ACTIONS, links.len()) == Step::IntoPage {
                self.navigation.cursor = None;
                self.navigation.popover = None;
                window.focus(&self.root_focus, cx);
            } else {
                self.navigation.cursor = Some(cursor);
            }
        } else if key == "enter" || key == "space" {
            match cursor.row {
                Row::Tabs if cursor.col < self.game_tabs().len() => {
                    let tab = self.game_tabs()[cursor.col];
                    self.open_tab(tab, cx);
                }
                Row::Tabs => match Action::ALL[cursor.col - self.game_tabs().len()] {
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
