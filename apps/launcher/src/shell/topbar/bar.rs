use crate::ui::scale::{Hit, fixed};
use crate::ui::theme::Palette;
use crate::ui::{logo, wordmark, wordmark_on_light};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_i18n::{tr, trn};

use super::fit::{self, Account};
use super::overflow::Link;
use super::{BAR_HEIGHT, Popover, SUB_HEIGHT, filled_icon, presence_dot};
use crate::shell::tabs::{Row, Tab, group_split};
use crate::shell::{Page, Shell};

impl Shell {
    pub(in crate::shell) fn top_bar(
        &self,
        p: Palette,
        layout_width: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let shown_tabs = self.game_tabs();
        let labels: Vec<&str> = shown_tabs.iter().map(|t| t.label()).collect();
        let split = group_split(shown_tabs);
        let status = self.account_status();
        let who = self
            .account
            .display_name()
            .map(|n| (n.chars().count(), status.chars().count()));
        let locked = if who.is_none() {
            shown_tabs.iter().filter(|t| t.needs_session()).count()
        } else {
            0
        };
        let strip = fit::Strip {
            labels: &labels,
            split,
            locked,
        };
        let step = fit::choose(fit::bar_width(layout_width, window_buttons(window)), &strip, who);
        let collapsed = step.collapsed();
        let account = step.account();
        let current = self.current_tab();
        let focus = self
            .navigation
            .cursor
            .filter(|c| c.row == Row::Tabs)
            .map(|c| c.col);
        let left = h_flex()
            .id("notch-left")
            .flex_shrink_0()
            .items_center()
            .gap(fixed(10.))
            .ml(fixed(fit::INSET))
            .child(logo(42.))
            .when(step.wordmark(), |d| {
                d.child(if p.chrome.l > 0.5 {
                    wordmark_on_light(84.)
                } else {
                    wordmark(84.)
                })
            });
        let tabs = if collapsed {
            self.tab_menu(current, focus, p, cx).into_any_element()
        } else {
            self.tab_strip(shown_tabs, current, focus, step.tight(), p, cx)
        };
        let action_focus = |a: usize| focus == Some(shown_tabs.len() + a);
        let notices = self.bell_count(cx);
        let actions = h_flex()
            .flex_shrink_0()
            .gap(fixed(4.))
            .mr(fixed(6.))
            .child(self.bell(notices, action_focus(0), p, cx))
            .child(
                self.icon_button(
                    "open-settings",
                    IconName::Settings,
                    tr("Settings"),
                    action_focus(1),
                    p,
                )
                .when(self.navigation.page == Page::Settings, |d| d.bg(p.selected))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.navigation.cursor = None;
                    this.navigation.popover = None;
                    this.open_page(Page::Settings, cx);
                })),
            );
        let right = h_flex()
            .id("top-bar-right")
            .flex_1()
            .items_center()
            .justify_end()
            .gap(fixed(10.))
            .pr(fixed(fit::ACCOUNT_MARGIN))
            .child(actions)
            .child(self.account_block(account, status, action_focus(2), p, cx));
        let bar = h_flex()
            .id("top-bar")
            .w_full()
            .h_full()
            .items_stretch()
            .gap(fixed(fit::GAP))
            .child(h_flex().id("top-bar-left").flex_1().child(left))
            .child(
                self.game_fade(
                    "game-fade-tabs",
                    0.,
                    h_flex()
                        .id("top-bar-tabs")
                        .flex_shrink_0()
                        .items_center()
                        .child(tabs),
                    cx.reduce_motion(),
                ),
            )
            .child(right);
        #[cfg(target_os = "windows")]
        {
            let radii = gpui_kit::component::window_corner_radii(window, cx);
            h_flex()
                .h(fixed(BAR_HEIGHT))
                .flex_shrink_0()
                .rounded_tl(radii.top_left)
                .rounded_tr(radii.top_right)
                .bg(p.chrome)
                .overflow_hidden()
                .child(
                    bar.flex_1()
                        .min_w_0()
                        .window_control_area(WindowControlArea::Drag),
                )
                .child(caption_controls(window, p))
                .into_any_element()
        }
        #[cfg(not(target_os = "windows"))]
        crate::ui::title_bar(p)
            .h(fixed(BAR_HEIGHT))
            .pl(fixed(0.))
            .border_0()
            .child(bar)
            .into_any_element()
    }

    pub(super) fn icon_button(
        &self,
        id: &'static str,
        icon: IconName,
        tip: &'static str,
        focused: bool,
        p: Palette,
    ) -> Stateful<Div> {
        h_flex()
            .id(id)
            .size(fixed(44.))
            .items_center()
            .justify_center()
            .rounded(fixed(8.))
            .border_1()
            .cursor_pointer()
            .occlude()
            .text_color(p.text_muted)
            .border_color(if focused { p.accent } else { transparent_black() })
            .hover(move |s| s.bg(p.hover).text_color(p.text))
            .tooltip(move |window, cx| Tooltip::new(tip).build(window, cx))
            .child(Icon::new(icon).size(fixed(24.)))
    }

    pub(super) fn bell(
        &self,
        count: usize,
        focused: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let open = self.navigation.popover == Some(Popover::Notices);
        div()
            .relative()
            .child(
                self.icon_button("open-notices", IconName::Bell, tr("Notifications"), focused, p)
                    .when(open, |d| d.bg(p.selected))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.navigation.cursor = None;
                        this.open_popover(Popover::Notices, cx);
                    })),
            )
            .when(count > 0, |d| {
                d.child(
                    div()
                        .absolute()
                        .top(fixed(1.))
                        .right(fixed(0.))
                        .min_w(fixed(15.))
                        .h(fixed(15.))
                        .px(fixed(4.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .bg(p.accent)
                        .text_color(p.on_accent)
                        .text_size(fixed(10.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(badge_text(count)),
                )
            })
    }

    pub(super) fn account_block(
        &self,
        account: Account,
        status: String,
        focused: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let open = self.navigation.popover == Some(Popover::Account);
        let Some(name) = self.account.display_name() else {
            let busy = self.account.busy;
            let game_busy = self.game_busy();
            return h_flex()
                .id("login")
                .occlude()
                .h(fixed(40.))
                .flex_shrink_0()
                .items_center()
                .gap(fixed(8.))
                .px(fixed(if account == Account::IconOnly { 11. } else { 16. }))
                .rounded(fixed(8.))
                .border_1()
                .border_color(if focused { p.text } else { transparent_black() })
                .cursor_pointer()
                .text_size(fixed(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.on_accent)
                .bg(p.accent)
                .hover(move |s| s.bg(p.accent_hover))
                .when(busy || game_busy, |d| d.opacity(0.6))
                .when(game_busy, |d| {
                    d.tooltip(|window, cx| Tooltip::new(tr("Close the game to log in")).build(window, cx))
                })
                .child(Icon::new(IconName::UserPlus).size(fixed(18.)))
                .children((account != Account::IconOnly).then(|| {
                    if busy {
                        tr("Signing in\u{2026}")
                    } else {
                        tr("Log in")
                    }
                }))
                .on_click(cx.listener(|this, _, _, cx| this.open_login_sheet(cx)))
                .into_any_element();
        };
        let face = self.my_face(&name, 28., p).child(
            presence_dot(self.social.my_status(), 10., p.chrome, p)
                .absolute()
                .right(fixed(-2.))
                .bottom(fixed(-2.)),
        );
        let square = account == Account::IconOnly;
        h_flex()
            .id("account-block")
            .occlude()
            .h(fixed(44.))
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .gap(fixed(8.))
            .when(square, |d| d.w(fixed(44.)))
            .when(!square, |d| d.px(fixed(8.)))
            .rounded(fixed(8.))
            .border_1()
            .border_color(if focused { p.accent } else { transparent_black() })
            .cursor_pointer()
            .hover(move |s| s.bg(p.hover))
            .when(open, |d| d.bg(p.selected))
            .child(face)
            .children((!square).then(|| {
                v_flex()
                    .min_w_0()
                    .max_w(fixed(if account == Account::Small {
                        fit::CHIP_TEXT_SMALL
                    } else {
                        fit::CHIP_TEXT
                    }))
                    .child(
                        div()
                            .truncate()
                            .text_size(fixed(14.))
                            .line_height(fixed(17.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.text)
                            .child(name),
                    )
                    .when(account == Account::Full, |d| {
                        d.child(
                            div()
                                .truncate()
                                .text_size(fixed(12.))
                                .line_height(fixed(15.))
                                .text_color(p.text_muted)
                                .child(status),
                        )
                    })
            }))
            .children((!square).then(|| {
                Icon::new(IconName::ChevronDown)
                    .size(fixed(14.))
                    .text_color(p.text_muted)
            }))
            .on_click(cx.listener(|this, _, _, cx| {
                this.navigation.cursor = None;
                this.open_popover(Popover::Account, cx);
            }))
            .into_any_element()
    }

    /// The signed-in player's round picture, or their initial, `size` across, ready for a presence dot.
    pub(super) fn my_face(&self, name: &str, size: f32, p: Palette) -> Div {
        let id = self
            .account
            .session
            .as_ref()
            .and_then(|s| s.id.clone())
            .unwrap_or_else(|| name.to_owned());
        let image = self
            .account
            .avatar
            .as_ref()
            .filter(|_| self.account.session.as_ref().is_some_and(|s| s.avatar.is_some()));
        div()
            .relative()
            .flex_shrink_0()
            .size(fixed(size))
            .child(crate::ui::face(image, &id, name, size, p).size(fixed(size)))
    }

    /// The tabs: the left-hand group, the rule, and Time Trial, Multiplayer, Co-op and Friends, the last three locked
    /// signed out.
    pub(super) fn tab_strip(
        &self,
        tabs: &[Tab],
        current: Option<Tab>,
        focus: Option<usize>,
        tight: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let at = group_split(tabs).unwrap_or(tabs.len());
        let mut left = Vec::new();
        for (i, tab) in tabs[..at].iter().enumerate() {
            left.push(self.tab_button(*tab, Some(*tab) == current, focus == Some(i), tight, p, cx));
        }
        let strip = h_flex().items_center().gap(fixed(2.)).children(left);
        if at == tabs.len() {
            return strip.into_any_element();
        }
        let rule = div()
            .id("tab-rule")
            .w(fixed(1.))
            .h(fixed(28.))
            .mx(fixed(8.))
            .flex_shrink_0()
            .bg(p.border);
        let lock_at = if self.signed_in() {
            tabs.len()
        } else {
            at + tabs[at..].iter().take_while(|t| !t.needs_session()).count()
        };
        let mut right = Vec::new();
        for (i, tab) in tabs.iter().enumerate().take(lock_at).skip(at) {
            right.push(self.tab_button(*tab, Some(*tab) == current, focus == Some(i), tight, p, cx));
        }
        let locked = (lock_at < tabs.len()).then(|| {
            self.locked_group(
                &tabs[lock_at..],
                focus.is_some_and(|f| (lock_at..tabs.len()).contains(&f)),
                tight,
                p,
                cx,
            )
        });
        strip
            .child(rule)
            .child(
                h_flex()
                    .items_center()
                    .gap(fixed(2.))
                    .children(right)
                    .children(locked),
            )
            .into_any_element()
    }

    /// The right-hand group while signed out: locked tabs that frost over on hover with a line saying to log in
    /// (only "Log in" over a single tab, which the whole line would spill past), and open the log in sheet on a
    /// click.
    fn locked_group(
        &self,
        tabs: &[Tab],
        focused: bool,
        tight: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let frost = self.navigation.frost || focused;
        let faces: Vec<AnyElement> = tabs.iter().map(|t| locked_tab(*t, frost, !tight, p)).collect();
        let veil = frost.then(|| {
            let veil = h_flex()
                .absolute()
                .inset_0()
                .items_center()
                .justify_center()
                .rounded(fixed(10.))
                .bg(hsla(0., 0., 0., 0.35))
                .child(
                    h_flex()
                        .flex_shrink_0()
                        .gap(fixed(7.))
                        .px(fixed(14.))
                        .py(fixed(7.))
                        .items_center()
                        .rounded_full()
                        .border_1()
                        .border_color(p.border)
                        .bg(p.elevated.opacity(0.92))
                        .whitespace_nowrap()
                        .text_size(fixed(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text)
                        .child(
                            Icon::new(IconName::Lock)
                                .size(fixed(14.))
                                .text_color(p.accent_hover),
                        )
                        .child(match tabs.len() {
                            1 => tr("Log in"),
                            _ => tr("Log into the launcher to access this section"),
                        }),
                );
            if cx.reduce_motion() {
                veil.into_any_element()
            } else {
                veil.with_animation(
                    ("tab-frost", self.navigation.frost_seq),
                    Animation::new(std::time::Duration::from_millis(120)).with_easing(ease_out_quint()),
                    |el, t| el.opacity(t),
                )
                .into_any_element()
            }
        });
        h_flex()
            .id("locked-tabs")
            .relative()
            .h(fixed(BAR_HEIGHT - 8.))
            .px(fixed(4.))
            .gap(fixed(2.))
            .items_center()
            .occlude()
            .cursor_pointer()
            .children(faces)
            .children(veil)
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if this.navigation.frost != *hovered {
                    this.navigation.frost = *hovered;
                    this.navigation.frost_seq = this.navigation.frost_seq.wrapping_add(1);
                    cx.notify();
                }
            }))
            .on_click(cx.listener(|this, _, _, cx| {
                this.navigation.cursor = None;
                this.navigation.popover = None;
                this.open_login_sheet(cx);
            }))
            .into_any_element()
    }

    pub(super) fn tab_button(
        &self,
        tab: Tab,
        active: bool,
        focused: bool,
        tight: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let friends = (tab == Tab::Friends && self.signed_in())
            .then(|| (self.social.unread_total(), self.social.friends_online()));
        let badge = friends.and_then(|(unread, online)| {
            if unread > 0 {
                Some((badge_text(unread), p.accent, p.on_accent))
            } else {
                (online > 0).then(|| (badge_text(online), p.success, p.chrome))
            }
        });
        let online = friends
            .filter(|(unread, online)| *unread == 0 && *online > 0)
            .map(|(_, online)| online);
        v_flex()
            .id(SharedString::from(format!("tab-{}", tab.label())))
            .h(fixed(BAR_HEIGHT - 8.))
            .px(fixed(if tight { 10. } else { 22. }))
            .gap(fixed(4.))
            .items_center()
            .justify_center()
            .rounded(fixed(8.))
            .border_1()
            .cursor_pointer()
            .occlude()
            .text_size(fixed(13.))
            .font_weight(FontWeight::MEDIUM)
            .map(|d| {
                let d = if active {
                    d.bg(p.selected).text_color(p.text)
                } else {
                    d.text_color(p.text_muted)
                        .hover(move |s| s.bg(p.hover).text_color(p.text))
                };
                d.border_color(if focused { p.accent } else { transparent_black() })
            })
            .relative()
            .child(
                div()
                    .relative()
                    .child(match filled_icon(tab.icon(), cx).filter(|_| active) {
                        Some(data) => svg()
                            .data(&data)
                            .size(fixed(26.))
                            .text_color(tab.tint(&p))
                            .into_any_element(),
                        None => Icon::new(tab.icon()).size(fixed(26.)).into_any_element(),
                    })
                    .children(badge.map(|(n, bg, text)| {
                        div()
                            .absolute()
                            .top(fixed(-5.))
                            .left(fixed(17.))
                            .min_w(fixed(17.))
                            .h(fixed(17.))
                            .px(fixed(4.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .border_2()
                            .border_color(p.chrome)
                            .bg(bg)
                            .text_color(text)
                            .text_size(fixed(10.))
                            .font_weight(FontWeight::BOLD)
                            .child(n)
                    })),
            )
            .child(tab.label())
            .when_some(online, |d, count| {
                d.tooltip(move |window, cx| {
                    Tooltip::new(trn(count, "{count} friend online", "{count} friends online"))
                        .build(window, cx)
                })
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.navigation.cursor = None;
                this.navigation.popover = None;
                this.open_tab(tab, cx);
            }))
            .into_any_element()
    }

    pub(super) fn tab_menu(
        &self,
        current: Option<Tab>,
        focus: Option<usize>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let tabs = self.game_tabs();
        let split = group_split(tabs);
        let shown = focus
            .filter(|i| *i < tabs.len())
            .map(|i| tabs[i])
            .or(current)
            .map_or(tr("Menu"), |t| t.label());
        let shell = cx.entity().downgrade();
        Button::new("tab-menu")
            .outline()
            .h(fixed(34.))
            .label(shown)
            .dropdown_caret(true)
            .when(focus.is_some(), |b| b.border_color(p.accent))
            .dropdown_menu_with_anchor(Anchor::TopLeft, move |mut menu, _, _| {
                for (i, tab) in tabs.iter().copied().enumerate() {
                    if Some(i) == split {
                        menu = menu.separator();
                    }
                    let shell = shell.clone();
                    menu = menu.item(
                        PopupMenuItem::new(tab.label())
                            .checked(Some(tab) == current)
                            .on_click(move |_, _, cx| {
                                shell.update(cx, |s, cx| s.open_tab(tab, cx)).ok();
                            }),
                    );
                }
                menu
            })
    }

    pub(in crate::shell) fn sub_row(
        &self,
        p: Palette,
        layout_width: f32,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        let nav = self.sub_nav(layout_width)?;
        let focus = self
            .navigation
            .cursor
            .filter(|c| c.row == Row::Links)
            .map(|c| c.col);
        let inline_len = nav.inline.len();
        let more_active =
            nav.more.iter().any(|l| l.page == self.navigation.page) || focus.is_some_and(|f| f >= inline_len);
        let mut links: Vec<AnyElement> = nav
            .inline
            .iter()
            .enumerate()
            .map(|(i, l)| self.link(l, focus == Some(i), p, cx))
            .collect();
        if let Some(at) = nav.split.filter(|at| *at <= links.len()) {
            links.insert(
                at,
                div()
                    .id("sub-divider")
                    .w(fixed(1.))
                    .h_full()
                    .flex_shrink_0()
                    .bg(p.border)
                    .into_any_element(),
            );
        }
        let more = (!nav.more.is_empty()).then(|| {
            let shell = cx.entity().downgrade();
            let items: Vec<(SharedString, Page)> =
                nav.more.iter().map(|l| (l.label.clone(), l.page)).collect();
            let current = self.navigation.page;
            h_flex()
                .h_full()
                .items_center()
                .border_b_2()
                .border_color(if more_active {
                    p.accent
                } else {
                    transparent_black()
                })
                .child(
                    Button::new("sub-more")
                        .ghost()
                        .tap_sm()
                        .label(tr("More"))
                        .dropdown_caret(true)
                        .dropdown_menu_with_anchor(Anchor::TopLeft, move |mut menu, _, _| {
                            for (label, page) in &items {
                                let (shell, page) = (shell.clone(), *page);
                                menu = menu.item(
                                    PopupMenuItem::new(label.clone())
                                        .checked(page == current)
                                        .on_click(move |_, _, cx| {
                                            shell.update(cx, |s, cx| s.open_page(page, cx)).ok();
                                        }),
                                );
                            }
                            menu
                        }),
                )
        });
        Some(
            h_flex()
                .id("sub-row")
                .absolute()
                .top(fixed(BAR_HEIGHT))
                .left(self.sub_nav_left())
                .right_0()
                .justify_center()
                .child(
                    h_flex()
                        .id("sub-notch")
                        .h(fixed(SUB_HEIGHT))
                        .items_stretch()
                        .gap(fixed(26.))
                        .px(fixed(30.))
                        .rounded_b(fixed(16.))
                        .bg(p.chrome)
                        .children(links)
                        .children(more),
                ),
        )
    }

    pub(super) fn link(&self, link: &Link, focused: bool, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let active = self.navigation.page == link.page;
        let underline = self.current_tab().map_or(p.accent, |t| t.tint(&p));
        let page = link.page;
        let key = match page {
            Page::Section(i) => i + 100,
            _ => 0,
        };
        h_flex()
            .id(SharedString::from(format!("link-{}-{key}", link.label)))
            .h_full()
            .flex_shrink_0()
            .items_center()
            .gap(fixed(7.))
            .px(fixed(2.))
            .cursor_pointer()
            .border_b_2()
            .text_size(fixed(13.))
            .font_weight(if active {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            })
            .map(|d| {
                let d = if active {
                    d.text_color(p.text)
                } else {
                    d.text_color(p.text_muted).hover(move |s| s.text_color(p.text))
                };
                d.border_color(if active || focused {
                    underline
                } else {
                    transparent_black()
                })
            })
            .when(focused && !active, |d| d.bg(p.hover))
            .child(div().whitespace_nowrap().child(link.label.clone()))
            .children(link.count.map(|n| {
                div()
                    .px(fixed(6.))
                    .rounded_full()
                    .bg(if active { p.selected } else { p.elevated })
                    .text_size(fixed(11.))
                    .text_color(if active { p.accent_hover } else { p.text_muted })
                    .child(n.to_string())
            }))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.navigation.cursor = None;
                this.open_page(page, cx);
            }))
            .into_any_element()
    }
}

/// A count on a badge: the number, or 99+ past 99.
pub(super) fn badge_text(n: usize) -> String {
    if n > 99 { "99+".to_owned() } else { n.to_string() }
}

/// A tab of the right-hand group while signed out: its icon and label dimmed with a lock after the label, and
/// drawn as if through frosted glass while the group is hovered.
fn locked_tab(tab: Tab, frost: bool, lock: bool, p: Palette) -> AnyElement {
    let face = move || {
        v_flex()
            .gap(fixed(4.))
            .items_center()
            .text_size(fixed(13.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(p.text_muted)
            .child(Icon::new(tab.icon()).size(fixed(26.)))
            .child(
                h_flex()
                    .gap(fixed(4.))
                    .items_center()
                    .child(div().opacity(0.7).child(tab.label()))
                    .when(lock, |d| {
                        d.child(Icon::new(IconName::Lock).size(fixed(12.)).opacity(0.7))
                    }),
            )
    };
    const SMEAR: [(f32, f32); 8] = [
        (-3., 0.),
        (3., 0.),
        (0., -3.),
        (0., 3.),
        (-1.5, -1.5),
        (1.5, 1.5),
        (-1.5, 1.5),
        (1.5, -1.5),
    ];
    let body = if frost {
        div()
            .relative()
            .child(
                div()
                    .absolute()
                    .top(fixed(6.))
                    .left(fixed(0.))
                    .right(fixed(0.))
                    .h(fixed(30.))
                    .rounded_full()
                    .bg(tab.tint(&p).opacity(0.10))
                    .shadow(vec![BoxShadow {
                        color: tab.tint(&p).opacity(0.15),
                        offset: point(fixed(0.), fixed(0.)),
                        blur_radius: fixed(18.),
                        spread_radius: fixed(4.),
                        inset: false,
                    }]),
            )
            .child(face().opacity(0.))
            .children(
                SMEAR
                    .iter()
                    .map(|(x, y)| face().absolute().left(fixed(*x)).top(fixed(*y)).opacity(0.2)),
            )
            .into_any_element()
    } else {
        face().into_any_element()
    };
    v_flex()
        .h(fixed(BAR_HEIGHT - 8.))
        .px(fixed(if lock { 22. } else { 10. }))
        .items_center()
        .justify_center()
        .child(body)
        .into_any_element()
}

#[cfg(target_os = "windows")]
fn caption_controls(window: &Window, p: Palette) -> impl IntoElement {
    let controls = window.window_controls();
    let (maximize_icon, maximize_label) = if window.is_maximized() {
        (IconName::WindowRestore, tr("Restore"))
    } else {
        (IconName::WindowMaximize, tr("Maximize"))
    };
    let button = |area, icon, title: &'static str, close| {
        h_flex()
            .id(title)
            .window_control_area(area)
            .w(gpui_kit::component::TITLE_BAR_HEIGHT)
            .h_full()
            .justify_center()
            .items_center()
            .text_color(p.text_muted)
            .hover(move |s| {
                if close {
                    s.bg(p.error).text_color(p.chrome)
                } else {
                    s.bg(p.hover).text_color(p.text)
                }
            })
            .tooltip(move |window, cx| Tooltip::new(title).build(window, cx))
            .child(Icon::new(icon).size(fixed(16.)))
    };
    h_flex()
        .flex_shrink_0()
        .h_full()
        .border_l_1()
        .border_color(p.border_variant)
        .when(controls.minimize, |d| {
            d.child(button(
                WindowControlArea::Min,
                IconName::WindowMinimize,
                tr("Minimize"),
                false,
            ))
        })
        .when(controls.maximize, |d| {
            d.child(button(
                WindowControlArea::Max,
                maximize_icon,
                maximize_label,
                false,
            ))
        })
        .child(button(
            WindowControlArea::Close,
            IconName::WindowClose,
            tr("Close"),
            true,
        ))
}

/// How wide the window's own buttons are at the bar's right end.
pub(super) fn window_controls_width(window: &Window) -> f32 {
    window_buttons(window) as f32 * f32::from(gpui_kit::component::TITLE_BAR_HEIGHT)
}

fn window_buttons(window: &Window) -> usize {
    if cfg!(any(target_os = "macos", target_family = "wasm")) {
        return 0;
    }
    if cfg!(target_os = "linux") && !matches!(window.window_decorations(), Decorations::Client { .. }) {
        return 0;
    }
    let controls = window.window_controls();
    1 + usize::from(controls.minimize) + usize::from(controls.maximize)
}
