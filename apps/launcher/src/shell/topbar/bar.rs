//! The top bar: where you are on the left, what you play on the right. The logo, the sections, then the bell, the
//! game and Play, Send logs, Settings and the account.

use crate::ui::kit::DisplayText;
use crate::ui::scale::{fixed, font_px, line_px, px};
use crate::ui::theme::Palette;
use crate::ui::{logo, wordmark, wordmark_on_light};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_i18n::tr;

use super::fit::{self, Step};
use super::{BAR_HEIGHT, Popover, presence_dot};
use crate::shell::tabs::{Row, Tab};
use crate::shell::{Page, Shell};

impl Shell {
    pub(in crate::shell) fn top_bar(
        &self,
        p: Palette,
        layout_width: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tabs = self.nav_tabs();
        let signed_in = self.signed_in();
        let status = self.account_status();
        let who = self
            .account
            .display_name()
            .map(|n| (n.chars().count(), status.chars().count()));
        let parts = fit::Parts {
            labels: tabs.iter().map(|t| t.label().chars().count()).collect(),
            locked: if signed_in {
                0
            } else {
                tabs.iter().filter(|t| t.needs_session()).count()
            },
            game: self.games.active.info().name.chars().count(),
            play: self.play_width(),
            who,
        };
        let units = (layout_width - window_controls_width(window)) / crate::ui::scale::current();
        let step = fit::choose(units, &parts);
        let current = self.current_tab();
        let focus = self
            .navigation
            .cursor
            .filter(|c| c.row == Row::Tabs)
            .map(|c| c.col);
        let n = tabs.len();
        let action_focus = |a: usize| focus == Some(n + a);
        let brand = h_flex()
            .id("top-logo")
            .flex_shrink_0()
            .items_center()
            .gap(px(6.))
            .mr(px(22.))
            .child(logo(44.))
            .when(step.wordmark(), |d| {
                d.child(if p.chrome.l > 0.5 {
                    wordmark_on_light(80.)
                } else {
                    wordmark(80.)
                })
            });
        let nav = if step.nav_menu() {
            h_flex()
                .h_full()
                .items_center()
                .child(self.tab_menu(&tabs, current, focus, p, cx))
                .into_any_element()
        } else {
            h_flex()
                .id("top-nav")
                .h_full()
                .flex_shrink_0()
                .items_stretch()
                .gap(px(4.))
                .children(tabs.iter().enumerate().map(|(i, tab)| {
                    self.nav_tab(
                        *tab,
                        Some(*tab) == current,
                        focus == Some(i),
                        step,
                        !signed_in && tab.needs_session(),
                        p,
                        cx,
                    )
                }))
                .into_any_element()
        };
        let settings_open = self.navigation.page == Page::Settings;
        let settings = h_flex()
            .id("open-settings")
            .h(px(40.))
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .when(step.settings_label(), |d| d.px(px(14.)))
            .when(!step.settings_label(), |d| d.w(px(40.)))
            .rounded(px(8.))
            .cursor_pointer()
            .occlude()
            .font_weight(FontWeight::MEDIUM)
            .text_size(font_px(14.))
            .bg(if settings_open { p.selected } else { p.hover })
            .text_color(p.text)
            .hover(move |s| s.bg(p.border))
            .when(action_focus(1), |d| d.border_1().border_color(p.accent))
            .child(Icon::new(IconName::Settings).size(px(17.)))
            .when(step.settings_label(), |d| d.child(tr("Settings")))
            .when(!step.settings_label(), |d| {
                d.tooltip(|window, cx| Tooltip::new(tr("Settings")).build(window, cx))
            })
            .on_click(cx.listener(|this, _, _, cx| {
                this.navigation.cursor = None;
                this.navigation.popover = None;
                this.open_page(Page::Settings, cx);
            }));
        let send_logs_tip = crate::dialogs::send_logs::label();
        let send_logs = h_flex()
            .id("top-send-logs")
            .h(px(40.))
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .when(step.settings_label(), |d| d.px(px(14.)))
            .when(!step.settings_label(), |d| d.w(px(40.)))
            .rounded(px(8.))
            .cursor_pointer()
            .occlude()
            .font_weight(FontWeight::MEDIUM)
            .text_size(font_px(14.))
            .bg(p.hover)
            .text_color(p.text)
            .hover(move |s| s.bg(p.border))
            .child(Icon::new(crate::dialogs::send_logs::icon()).size(px(17.)))
            .when(step.settings_label(), |d| {
                d.child(crate::dialogs::send_logs::short_label())
            })
            .tooltip(move |window, cx| Tooltip::new(send_logs_tip).build(window, cx))
            .on_click(cx.listener(|this, _, window, cx| this.send_logs(window, cx)));
        let notices = self.bell_count(cx);
        let right = h_flex()
            .id("top-bar-right")
            .flex_shrink_0()
            .h_full()
            .items_center()
            .gap(px(fit::GAP))
            .child(self.bell(notices, action_focus(0), p, cx))
            .child(self.launch_control(step.game_name(), p, cx))
            .child(send_logs)
            .child(settings)
            .child(self.account_block(step, status, action_focus(2), p, cx));
        let bar = h_flex()
            .id("top-bar")
            .size_full()
            .items_stretch()
            .pl(px(fit::PAD_LEFT))
            .pr(px(fit::PAD_RIGHT))
            .gap(px(fit::GAP))
            .child(h_flex().flex_shrink_0().items_center().child(brand))
            .child(self.game_fade(
                "game-fade-tabs",
                0.,
                h_flex().h_full().flex_shrink_0().child(nav),
                cx.reduce_motion(),
            ))
            .child(div().flex_1().min_w_0())
            .child(right);
        let height = px(BAR_HEIGHT);
        #[cfg(target_os = "windows")]
        {
            let radii = gpui_kit::component::window_corner_radii(window, cx);
            h_flex()
                .h(height)
                .flex_shrink_0()
                .rounded_tl(radii.top_left)
                .rounded_tr(radii.top_right)
                .bg(p.chrome)
                .border_b_1()
                .border_color(p.border_variant)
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
            .h(height)
            .pl(fixed(0.))
            .border_0()
            .border_b_1()
            .border_color(p.border_variant)
            .child(bar)
            .into_any_element()
    }

    /// A section in the bar: its icon and name, lit in the section's colour from below with a line under it when
    /// it is open. A section that needs a session shows a lock signed out and opens the log in sheet.
    #[allow(clippy::too_many_arguments)]
    fn nav_tab(
        &self,
        tab: Tab,
        active: bool,
        focused: bool,
        step: Step,
        locked: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tint = tab.tint(&p);
        let label = step.nav_labels();
        let group = SharedString::from(format!("nav-{}", tab.label()));
        let tip = match (locked, label) {
            (true, _) => Some(tr("Log in to use this")),
            (false, false) => Some(tab.label()),
            (false, true) => None,
        };
        h_flex()
            .id(SharedString::from(format!("tab-{}", tab.label())))
            .group(group.clone())
            .relative()
            .h_full()
            .flex_shrink_0()
            .px(px(15.))
            .gap(px(9.))
            .items_center()
            .cursor_pointer()
            .occlude()
            .whitespace_nowrap()
            .text_size(font_px(15.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(if active { p.text } else { p.text_muted })
            .when(active, |d| {
                d.bg(linear_gradient(
                    0.,
                    linear_color_stop(tint.opacity(0.2), 0.),
                    linear_color_stop(tint.opacity(0.), 0.8),
                ))
            })
            .when(!active, |d| d.hover(move |s| s.text_color(p.text)))
            .when(focused && !active, |d| d.bg(p.hover))
            .when(locked, |d| d.opacity(0.7))
            .child(
                div()
                    .flex()
                    .items_center()
                    .text_color(if active { tint } else { p.text_placeholder })
                    .group_hover(group, move |s| s.text_color(tint))
                    .child(Icon::new(tab.icon()).size(px(20.))),
            )
            .when(label, |d| d.child(tab.label()))
            .when(locked && label, |d| {
                d.child(
                    Icon::new(IconName::Lock)
                        .size(px(13.))
                        .text_color(p.text_placeholder),
                )
            })
            .when(active, |d| {
                d.child(crate::ui::motion::grow_from_centre(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom(px(-1.))
                        .h(px(3.))
                        .bg(tint),
                    "underline",
                ))
            })
            .when_some(tip, |d, tip| {
                d.tooltip(move |window, cx| Tooltip::new(tip).build(window, cx))
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.navigation.cursor = None;
                this.navigation.popover = None;
                this.open_tab(tab, cx);
            }))
            .into_any_element()
    }

    fn bell(&self, count: usize, focused: bool, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let open = self.navigation.popover == Some(Popover::Notices);
        div()
            .relative()
            .flex_shrink_0()
            .child(
                h_flex()
                    .id("open-notices")
                    .size(px(40.))
                    .items_center()
                    .justify_center()
                    .rounded(px(8.))
                    .cursor_pointer()
                    .occlude()
                    .text_color(p.text_muted)
                    .when(open, |d| d.bg(p.hover).text_color(p.text))
                    .when(focused, |d| d.border_1().border_color(p.accent))
                    .hover(move |s| s.bg(p.hover).text_color(p.text))
                    .tooltip(|window, cx| Tooltip::new(tr("Notifications")).build(window, cx))
                    .child(Icon::new(IconName::Bell).size(px(19.)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.navigation.cursor = None;
                        this.open_popover(Popover::Notices, cx);
                    })),
            )
            .when(count > 0, |d| {
                d.child(crate::ui::motion::fade_in(
                    div()
                        .absolute()
                        .top(px(-3.))
                        .right(px(-3.))
                        .min_w(px(18.))
                        .h(px(18.))
                        .px(px(4.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .border_2()
                        .border_color(p.chrome)
                        .bg(p.accent)
                        .text_color(p.on_accent)
                        .text_size(font_px(10.))
                        .font_weight(FontWeight::BOLD)
                        .child(badge_text(count)),
                    SharedString::from(format!("notice-badge-{count}")),
                ))
            })
            .child(self.tours.target(super::ANCHOR_NOTICES))
    }

    fn account_block(
        &self,
        step: Step,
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
                .h(px(40.))
                .flex_shrink_0()
                .items_center()
                .gap(px(8.))
                .px(px(16.))
                .rounded(px(8.))
                .when(focused, |d| d.border_1().border_color(p.text))
                .cursor_pointer()
                .text_size(font_px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.on_accent)
                .bg(p.accent)
                .hover(move |s| s.bg(p.accent_hover))
                .when(busy || game_busy, |d| d.opacity(0.6))
                .when(game_busy, |d| {
                    d.tooltip(|window, cx| Tooltip::new(tr("Close the game to log in")).build(window, cx))
                })
                .child(Icon::new(IconName::UserPlus).size(px(17.)))
                .child(if busy {
                    tr("Signing in\u{2026}")
                } else {
                    tr("Log in")
                })
                .on_click(cx.listener(|this, _, _, cx| this.open_login_sheet(cx)))
                .into_any_element();
        };
        let face = self.my_face(&name, 36., p).child(
            presence_dot(self.social.my_status(), 9., p.surface, p)
                .absolute()
                .right(fixed(-2.))
                .bottom(fixed(-2.)),
        );
        let full = step.account_name();
        div()
            .relative()
            .flex_shrink_0()
            .child(
                h_flex()
                    .id("account-block")
                    .occlude()
                    .h(px(48.))
                    .items_center()
                    .gap(px(10.))
                    .pl(px(6.))
                    .pr(px(if full { 12. } else { 8. }))
                    .rounded(px(8.))
                    .bg(if open { p.border } else { p.surface })
                    .when(focused, |d| d.border_1().border_color(p.accent))
                    .cursor_pointer()
                    .hover(move |s| s.bg(p.border))
                    .child(face)
                    .when(full, |d| {
                        d.child(
                            v_flex()
                                .min_w_0()
                                .max_w(px(150.))
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(font_px(14.))
                                        .line_height(line_px(18.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(p.text)
                                        .child(name.clone()),
                                )
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(font_px(12.5))
                                        .line_height(line_px(16.))
                                        .text_color(p.text_muted)
                                        .child(status),
                                ),
                        )
                    })
                    .child(
                        Icon::new(IconName::ChevronDown)
                            .size(px(14.))
                            .text_color(p.text_placeholder),
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.navigation.cursor = None;
                        this.open_popover(Popover::Account, cx);
                    })),
            )
            .child(self.tours.target(super::ANCHOR_ACCOUNT))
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
            .size(px(size))
            .child(crate::ui::face(image, &id, name, size, p).size(px(size)))
    }

    /// The sections as one menu, for a window too narrow for the bar.
    fn tab_menu(
        &self,
        tabs: &[Tab],
        current: Option<Tab>,
        focus: Option<usize>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let tabs = tabs.to_vec();
        let shown = focus.filter(|i| *i < tabs.len()).map(|i| tabs[i]).or(current);
        let shell = cx.entity().downgrade();
        let tint = shown.map_or(p.accent, |t| t.tint(&p));
        Button::new("tab-menu")
            .ghost()
            .h(px(40.))
            .child(
                h_flex()
                    .gap(px(9.))
                    .items_center()
                    .text_size(font_px(15.))
                    .font_weight(FontWeight::MEDIUM)
                    .children(shown.map(|t| Icon::new(t.icon()).size(px(20.)).text_color(tint)))
                    .child(shown.map_or(tr("Menu"), |t| t.label()))
                    .child(
                        Icon::new(IconName::ChevronDown)
                            .size(px(14.))
                            .text_color(p.text_placeholder),
                    ),
            )
            .when(focus.is_some(), |b| b.border_color(p.accent))
            .dropdown_menu_with_anchor(Anchor::TopLeft, move |mut menu, _, _| {
                for tab in tabs.iter().copied() {
                    let shell = shell.clone();
                    menu = menu.item(
                        PopupMenuItem::new(tab.label())
                            .icon(tab.icon())
                            .checked(Some(tab) == current)
                            .on_click(move |_, _, cx| {
                                shell.update(cx, |s, cx| s.open_tab(tab, cx)).ok();
                            }),
                    );
                }
                menu
            })
    }
}

/// A count on a badge: the number, or 99+ past 99.
pub(super) fn badge_text(n: usize) -> String {
    if n > 99 { "99+".to_owned() } else { n.to_string() }
}

/// A name in display type, for the headers of the bar's panels.
pub(super) fn display_name(text: impl Into<SharedString>, size: f32) -> Div {
    div().display(size).truncate().child(text.into())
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
