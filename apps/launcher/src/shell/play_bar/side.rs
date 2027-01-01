//! The play bar of a game the launcher plays through its own services: the copy, what Play will do, and Play.

use crate::ui::scale::{font_px, px};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Disableable, Icon, Side as MenuSide, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::game::StoreId;
use swofty_core::game_folder::busy::Count;
use swofty_core::games::f1_manager_24::tracks::READING;
use swofty_i18n::{tr, trf, trn};

use super::{badge, launch_failed, link, status_row};
use crate::shell::Shell;
use crate::shell::games::{Side, SideState, store_label};
use crate::ui::theme::Palette;

/// How far the first Play with new track files has read them.
fn reading_line(c: Count) -> String {
    trf!(
        "Checking the track files, only once: {done} of {total} MB",
        done = c.done,
        total = c.total
    )
}

fn store_colour(store: Option<StoreId>, p: Palette) -> Hsla {
    match store {
        Some(StoreId::Steam { .. }) => p.accent,
        Some(StoreId::Epic { .. }) => p.text,
        Some(StoreId::EaApp { .. }) => p.warning,
        None => p.text_muted,
    }
}

impl Shell {
    pub(super) fn side_info(
        &self,
        side: &Side,
        p: Palette,
        wide: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let width = if wide { 320. } else { 240. };
        let name = side.def.info.name;
        let muted = |s: String| {
            div()
                .min_w_0()
                .text_size(font_px(12.))
                .text_color(p.text_placeholder)
                .truncate()
                .child(s)
                .into_any_element()
        };
        let text = |title: String, line: AnyElement| {
            v_flex()
                .flex_1()
                .min_w_0()
                .items_start()
                .gap(px(1.))
                .child(
                    div()
                        .w_full()
                        .text_size(font_px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text)
                        .truncate()
                        .child(title),
                )
                .child(line)
        };
        let Some(copy) = side.copy() else {
            let (title, line) = match side.detected {
                true => (
                    trf!("{game} not found", game = name),
                    tr("Not in Steam or the Epic Games Launcher").to_owned(),
                ),
                false => (name.to_owned(), tr("Looking for the game…").to_owned()),
            };
            return v_flex()
                .w(px(width))
                .flex_shrink_1()
                .min_w(px(170.))
                .child(text(title, muted(line)))
                .into_any_element();
        };
        let title = match copy.build_id {
            Some(build) => trf!("{game} · build {build}", game = name, build = build),
            None => name.to_owned(),
        };
        let line = h_flex()
            .w_full()
            .min_w_0()
            .gap(px(6.))
            .child(badge(store_label(copy.store), store_colour(copy.store, p)))
            .child(muted(copy.dir.display().to_string()))
            .into_any_element();
        let shell = cx.entity().downgrade();
        let copies = side.copies.clone();
        let active = copy.dir.clone();
        let game = side.game();
        Button::new("side-copy-switcher")
            .ghost()
            .h(px(48.))
            .w(px(width))
            .flex_shrink_1()
            .min_w(px(170.))
            .px(px(8.))
            .ml(px(-8.))
            .child(
                h_flex()
                    .w_full()
                    .min_w_0()
                    .gap(px(8.))
                    .child(text(title, line))
                    .child(
                        Icon::new(IconName::ChevronsUpDown)
                            .size(px(14.))
                            .text_color(p.text_muted)
                            .flex_shrink_0(),
                    ),
            )
            .tooltip(trf!("Switch the copy of {game} Play uses", game = name))
            .disabled(side.run.is_some() || side.starting)
            .dropdown_menu_with_anchor(Anchor::BottomLeft, move |mut menu, _, _| {
                menu = menu
                    .min_w(px(360.))
                    .max_w(px(560.))
                    .check_side(MenuSide::Right)
                    .label(tr("Play this copy"));
                for c in &copies {
                    let (shell, dir) = (shell.clone(), c.dir.clone());
                    let store = c.store;
                    let build = c.build_id.map_or_else(
                        || tr("build unknown").to_owned(),
                        |b| trf!("build {build}", build = b),
                    );
                    let folder = c.dir.display().to_string();
                    menu = menu.item(
                        PopupMenuItem::element(move |_, _| {
                            v_flex()
                                .w_full()
                                .min_w_0()
                                .gap(px(3.))
                                .py(px(3.))
                                .child(
                                    h_flex()
                                        .gap(px(8.))
                                        .child(badge(store_label(store), store_colour(store, p)))
                                        .child(div().text_size(font_px(13.)).child(build.clone())),
                                )
                                .child(
                                    div()
                                        .text_size(font_px(12.))
                                        .text_color(p.text_muted)
                                        .truncate()
                                        .child(folder.clone()),
                                )
                        })
                        .checked(c.dir == active)
                        .on_click(move |_, _, cx| {
                            shell
                                .update(cx, |s, cx| s.pick_side_copy(game, dir.clone(), cx))
                                .ok();
                        }),
                    );
                }
                menu
            })
            .into_any_element()
    }

    pub(super) fn side_status(&self, side: &Side, p: Palette) -> AnyElement {
        let dot = |c: Hsla| div().size(px(7.)).rounded_full().bg(c).flex_shrink_0();
        let row = status_row();
        let addons = match side.on() {
            0 => tr("No addons on").to_owned(),
            on => trn(on, "{count} addon on", "{count} addons on"),
        };
        let addons = match self.prefs.use_profiles {
            true => format!("{} · {addons}", side.library.profile.name),
            false => addons,
        };
        let line = |row: Div, colour: Hsla, text: String| {
            row.text_color(p.text_muted)
                .child(dot(colour))
                .child(div().min_w_0().truncate().child(text))
                .into_any_element()
        };
        match side.state() {
            SideState::Running => {
                let pid = side.run.as_ref().map_or(0, |r| r.started.game_pid());
                let text = match side.armed.is_empty() {
                    true => trf!("Running · {addons} · pid {pid}", addons = addons, pid = pid),
                    false => trf!(
                        "Running · {addons} · room native on · pid {pid}",
                        addons = addons,
                        pid = pid
                    ),
                };
                line(row, p.success, text)
            }
            SideState::Stopping => line(row, p.warning, tr("Closing the game…").to_owned()),
            SideState::Starting => {
                let reading = swofty_core::counted().filter(|c| c.what == READING && c.total > 0);
                let text = match reading.map(reading_line).or_else(|| side.stage()) {
                    Some(stage) => stage,
                    None if self.prefs.use_profiles => {
                        trf!("Starting with profile {name}…", name = side.library.profile.name)
                    }
                    None => tr("Starting with the Swofty Core…").to_owned(),
                };
                line(row, p.accent, text)
            }
            _ if side.notice.is_some() => {
                launch_failed(row, side.notice.as_deref().unwrap_or_default(), p).into_any_element()
            }
            SideState::NoCore => row
                .text_color(p.warning)
                .child(Icon::new(IconName::TriangleAlert).size(px(16.)))
                .child(div().min_w_0().truncate().child(tr(
                    "The Swofty Core for this game is missing; reinstall the launcher",
                )))
                .into_any_element(),
            SideState::Ready => {
                let failed = side.ended.as_ref().filter(|e| !e.failed.is_empty()).map(|e| {
                    trf!(
                        "{addons} · {count} failed to load last time",
                        addons = addons,
                        count = e.failed.len()
                    )
                });
                let memory = self.low_memory_line();
                let warns = memory.as_ref().is_some_and(|m| !m.quiet);
                let colour = if warns || side.odd_file {
                    p.warning
                } else {
                    p.success
                };
                let odd = side.odd_file.then(|| {
                    let headline = trf!(
                        "{file} in your game folder isn't the original file.",
                        file = "steam_api64.dll"
                    );
                    let detail = tr("The game may not start. Verify the game files in Steam.").to_owned();
                    let others = failed
                        .iter()
                        .cloned()
                        .chain(memory.iter().flat_map(|m| [m.headline.clone(), m.help.clone()]));
                    let all: Vec<String> = [headline.clone(), detail.clone()]
                        .into_iter()
                        .chain(others)
                        .collect();
                    (headline, detail, all)
                });
                let (mut text, mut under) =
                    super::low_memory::beside(memory, failed, || match side.core_version() {
                        Some(v) => trf!("{addons} · Swofty Core {version}", addons = addons, version = v),
                        None => addons.clone(),
                    });
                let mut tip = None;
                if let Some((headline, detail, all)) = odd {
                    text = headline;
                    under = Some(detail);
                    tip = Some(all);
                }
                let log = side
                    .ended
                    .as_ref()
                    .map(|e| {
                        e.session
                            .join(swofty_core::games::overcooked_2::session::LOG_FILE)
                    })
                    .filter(|l| l.is_file());
                let row = row.text_color(p.text_muted).child(dot(colour)).child(
                    v_flex()
                        .id("side-ready-lines")
                        .min_w_0()
                        .gap(px(2.))
                        .child(div().min_w_0().truncate().child(text))
                        .children(
                            under
                                .map(|under| div().min_w_0().text_size(font_px(12.)).truncate().child(under)),
                        )
                        .when_some(tip, |d, tip| {
                            d.tooltip(move |window, cx| {
                                let tip = tip.clone();
                                Tooltip::element(move |_, _| {
                                    v_flex().max_w(px(480.)).gap(px(4.)).children(tip.clone())
                                })
                                .build(window, cx)
                            })
                        }),
                );
                match log {
                    Some(log) => row
                        .child(
                            link("side-core-log", tr("Core log"), p)
                                .on_click(move |_, _, cx| cx.open_with_system(&log)),
                        )
                        .into_any_element(),
                    None => row.into_any_element(),
                }
            }
            SideState::Detecting | SideState::NotFound => row.into_any_element(),
        }
    }

    pub(super) fn side_button(&self, side: &Side, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let state = side.state();
        let (icon, label, bg, fg, enabled) = match state {
            SideState::Ready => (IconName::Play, tr("Play"), p.accent_fill, p.on_accent, true),
            SideState::Running => (IconName::Square, tr("Stop"), p.elevated, p.error, true),
            SideState::Starting => (
                IconName::LoaderCircle,
                tr("Launching…"),
                p.elevated,
                p.accent,
                false,
            ),
            SideState::Stopping => (
                IconName::LoaderCircle,
                tr("Stopping…"),
                p.elevated,
                p.accent,
                false,
            ),
            SideState::Detecting => (
                IconName::LoaderCircle,
                tr("Play"),
                p.elevated,
                p.text_muted,
                false,
            ),
            SideState::NotFound | SideState::NoCore => {
                (IconName::Play, tr("Play"), p.elevated, p.text_muted, false)
            }
        };
        let ready = state == SideState::Ready;
        let running = state == SideState::Running;
        let game = side.game();
        let invited = ready && self.games.invited == Some(side.game());
        div()
            .id("play")
            .h(px(crate::shell::topbar::ACTION_HEIGHT))
            .w(px(super::PLAY_WIDTH))
            .flex_shrink_0()
            .rounded(px(8.))
            .when(invited, |d| d.shadow(super::invited_ring(p)))
            .bg(bg)
            .text_color(fg)
            .flex()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .when(ready, |d| d.hover(move |s| s.bg(p.accent_fill_hover)))
            .when(running, |d| d.hover(move |s| s.bg(p.selected)))
            .when(enabled, |d| d.cursor_pointer())
            .map(|d| match icon {
                IconName::LoaderCircle => d.child(Spinner::new().icon(icon).with_size(px(18.))),
                _ => d.child(Icon::new(icon).size(px(18.))),
            })
            .child(
                div()
                    .text_size(font_px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(label),
            )
            .when(enabled, |d| {
                d.on_click(cx.listener(move |this, _, window, cx| {
                    if running {
                        this.stop_side(game, cx);
                    } else {
                        this.play_side(window, cx);
                    }
                }))
            })
            .into_any_element()
    }
}
