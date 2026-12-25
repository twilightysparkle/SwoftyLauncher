use crate::shell::notices::Notify;
use crate::ui::motion::{Enter, Motion};
use crate::ui::scale::{font_px, px};
use crate::ui::theme::palette;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::time::Instant;
use swofty_core::game::GameId;

use super::{Page, PlayState, Shell};

/// The height of the status strip with two lines in it.
const STATUS_STRIP: f32 = 65.;

/// The window and content sizes the last frame was laid out at.
pub(crate) struct Layout {
    pub(crate) window_width: f32,
    pub(crate) content_width: f32,
    /// The window's height in layout units, less the status strip over the page.
    pub(crate) page_height: f32,
    pub(crate) short: bool,
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _step = crate::app::app_log::ui_step("drawing the window");
        let started = Instant::now();
        self.painted = Instant::now();
        let p = palette(cx);
        self.show_waiting_notices(window, cx);
        if let Some(wizard) = self.onboarding_view(p, cx) {
            self.ads.begin(false);
            return wizard
                .children(self.popup_layer(p, cx))
                .children(self.ads.sweep());
        }
        if let Some(found) = self.found_data_view(p, cx) {
            self.ads.begin(false);
            return found.children(self.popup_layer(p, cx)).children(self.ads.sweep());
        }
        let state = self.play_state();
        if self
            .ads
            .game(matches!(state, PlayState::Running | PlayState::Elsewhere(_)))
        {
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(crate::features::ads::RELEASE_AFTER)
                    .await;
                let released = this
                    .update(cx, |this, cx| {
                        let released = this.ads.release_for_game();
                        if released.is_some() {
                            cx.notify();
                        }
                        released
                    })
                    .ok()
                    .flatten();
                if let Some(released) = released {
                    released.finish();
                }
            })
            .detach();
        }
        let covered = self.ads_covered(window, cx);
        self.ads.begin(covered);
        let ad_video = self.ad_video(&state, p, cx);
        let wide = window.viewport_size().width > px(1500.);
        let short = window.viewport_size().height < px(760.);
        self.layout.short = short;
        let layout_width = f32::from(window.viewport_size().width);
        self.layout.content_width = crate::ui::scale::content_width(
            f32::from(window.viewport_size().width),
            crate::ui::scale::current(),
        );
        self.layout.window_width = layout_width;
        self.layout.content_width = (self.layout.content_width - self.dock_width()).max(320.);
        let strip = self.status_strip(p, cx);
        self.layout.page_height = f32::from(window.viewport_size().height) / crate::ui::scale::current()
            - if strip.is_some() { STATUS_STRIP } else { 0. };
        self.sync_sliders(window, cx);
        self.sync_blocks(window, cx);
        self.db_pending_tab(window, cx);
        if self.navigation.page == Page::Database {
            self.sync_db(window, cx);
        }
        let own_store = self.games.side().is_some();
        let content = match self.navigation.page {
            Page::News => self.news_page(p, short, cx),
            Page::Importer => self.importer_page(p, cx),
            Page::Tools => v_flex()
                .id("tools-page-scroll")
                .size_full()
                .overflow_y_scroll()
                .child(div().flex_shrink_0().child(self.tools_page(p, cx)))
                .into_any_element(),
            Page::Addons => self.addons_page(p, cx),
            Page::LibraryTools => self.library_tools_page(p, window, cx),
            Page::Browser => self.browser_page(p, cx),
            Page::Modpacks => self.modpacks_page(p, cx),
            Page::Levels => self.levels_page(p, cx),
            Page::SaveEditor => self.save_editor_page(p, cx),
            Page::Downloads => self.downloads_page(p, cx),
            Page::Shaders => self.shaders.clone().into_any_element(),
            Page::Database => self.db_page(p, cx),
            Page::Careers => self.careers_page(p, wide, cx),
            Page::Multiplayer if self.games.active == GameId::F1Manager24 => self.manager_page(p, window, cx),
            Page::Multiplayer => self.multiplayer_page(p, window, cx),
            Page::Coop => self.coop_page(p, window, cx),
            Page::Online => self.online_page(p, window, cx),
            Page::Moderation => self.time_trial_page(p, window, cx),
            Page::Store => self.store_page(p, window, cx),
            Page::Settings => self.settings_page(p, cx),
            Page::Friends => crate::features::social::friends_page(self, window, cx),
            Page::Profile => crate::features::social::profile_page(self, window, cx),
            Page::Section(i) => self.section_page(i, p, cx),
        };
        if self.overlays.dropping && !cx.has_active_drag() {
            self.overlays.dropping = false;
        }
        let section = self.section_bar(p, cx);
        let sub_height = section.as_ref().map(|s| s.1);
        let section = section.map(|s| s.0);
        let dock = self.dock_panel(p, window, cx);
        let tint = self.current_tab().map_or(p.accent, |t| t.tint(&p));
        let page = self.page_name();
        let content = if self.navigation.transition == 0 {
            content
        } else {
            div()
                .size_full()
                .child(content)
                .enter(("page-enter", self.navigation.transition), Enter::RISE)
        };
        let tree = v_flex()
            .id("shell")
            .relative()
            .track_focus(&self.root_focus)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| this.nav_key(ev, window, cx)))
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|this, _, _, cx| {
                    if this.page_back(cx) {
                        cx.stop_propagation();
                    }
                }),
            )
            .size_full()
            .on_drag_move::<ExternalPaths>(cx.listener(|this, _, _, cx| {
                if !this.overlays.dropping {
                    this.overlays.dropping = true;
                    cx.notify();
                }
            }))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.drop_paths(paths.paths().to_vec(), window, cx)
            }))
            .bg(p.background)
            .text_color(p.text)
            .font_family(crate::ui::tokens::font::BODY)
            .text_size(font_px(14.))
            .child(self.top_bar(p, layout_width, window, cx))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .child(
                        self.game_fade(
                            "game-fade-page",
                            8.,
                            v_flex()
                                .relative()
                                .flex_1()
                                .h_full()
                                .min_w_0()
                                .overflow_hidden()
                                .bg(p.background)
                                .children(strip)
                                .children(section)
                                .child(
                                    h_flex()
                                        .relative()
                                        .flex_1()
                                        .min_h_0()
                                        .min_w_0()
                                        .child(
                                            div()
                                                .absolute()
                                                .top_0()
                                                .left_0()
                                                .right_0()
                                                .h(px(220.))
                                                .bg(crate::ui::kit::section_wash(tint, p)),
                                        )
                                        .child(v_flex().flex_1().h_full().min_w_0().child(content)),
                                ),
                            cx.reduce_motion(),
                        ),
                    )
                    .children(dock),
            )
            .children(self.download_notch(p, sub_height, window, cx))
            .children(self.popover_layer(p, window, cx))
            .children(self.popup_layer(p, cx))
            .children(self.update_bar(p))
            .children(ad_video)
            .children(self.task_dialog(p, window, cx))
            .children(self.crash_overlay(p, cx).filter(|_| !own_store))
            .children(self.multiplayer_dialog(p, cx).filter(|_| !own_store))
            .children(self.manager_dialog(p, window, cx))
            .children(self.multiplayer_outro(p, cx).filter(|_| !own_store))
            .children(self.ban_overlay(p, cx))
            .children(self.login_sheet_overlay(p, cx))
            .children(self.email_login_overlay(p, cx))
            .children(crate::features::social::overlay(self, window, cx))
            .children(self.profile_editor(p, cx))
            .children(self.report_dialog(p, cx))
            .children(self.data_move_overlay(p, cx))
            .when(self.overlays.dropping, |d| d.child(self.drop_overlay(p)))
            .children(self.scale_rescue(p, window, cx))
            .children(self.tour_layer(p, window, cx))
            .children(self.design_survey(p, cx))
            .children(self.binding_layer(p, cx))
            .children(self.consent_probe(p))
            .children(self.ads.sweep());
        self.note_slow("render", page, started);
        tree
    }
}

impl Shell {
    /// Shows the notices left by work without a window, over whichever page is up: an addon that couldn't be
    /// installed from a shared profile's link has to say so on the welcome page too.
    fn show_waiting_notices(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let waiting = [
            &mut self.db.toasts,
            &mut self.browser.toasts,
            &mut self.addons.toasts,
            &mut self.account.toasts,
        ];
        for note in waiting.into_iter().flat_map(std::mem::take) {
            window.notify(note, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    /// The whole window can't be drawn in a test, so this reads the order in `render`.
    #[test]
    fn waiting_notices_are_shown_over_the_pages_that_replace_the_window() {
        let source = include_str!("render.rs");
        let render = source.split("fn render(").nth(1).unwrap();
        let render = render.split("\n    }\n").next().unwrap();
        let shown = render.find("self.show_waiting_notices(").unwrap();
        for page in ["self.onboarding_view(", "self.found_data_view("] {
            let view = render.find(page).unwrap();
            assert!(shown < view, "{page} comes before the notices");
            let early = render[view..].split("return ").nth(1).unwrap();
            let early = early.split(';').next().unwrap();
            assert!(early.contains(".popup_layer("), "{page} shows no notices");
        }
    }
}
