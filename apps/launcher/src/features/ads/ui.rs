//! Where the shell shows its ad slots: under the news page's release notes, a
//! band across the top of Discover and above an addon's page, a banner under the
//! Online filters, and a floating video while the game builds and starts.
//! Signed-in supporters, admins, Swofty Launcher Support and addon creators,
//! as the server's support status says, see none. `SWOFTY_ADS_VIDEO=1` shows
//! the video without pressing Play, even while [`VIDEO_LIVE`] is off.

use super::Unit;
use crate::features::time_trial::Load;
use crate::shell::{PlayState, Shell};
use crate::ui::scale::{Hit, px};
use crate::ui::theme::Palette;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Disableable, WindowExt, h_flex, v_flex};
use gpui_kit::*;
use std::time::{Duration, Instant};
use swofty_i18n::tr;

/// The narrowest page, in layout units, that shows a band across its top.
const BAND_MIN: f32 = 760.;

/// Whether the Play-start floating video unit (`video`) is live.
const VIDEO_LIVE: bool = true;

/// How long the video plays before it can be closed.
const VIDEO_SKIP: Duration = Duration::from_secs(5);

/// The video for one press of Play.
pub(crate) struct AdVideo {
    since: Instant,
    closed: bool,
}

fn label(p: Palette) -> Div {
    div()
        .text_size(px(11.))
        .text_color(p.text_placeholder)
        .child(tr("Advertisement"))
}

impl Shell {
    /// Whether an overlay could be over a slot: slots draw over everything in
    /// the window, so they hide while one is open. An open popup, such as the
    /// menu beside Play or a select's list, counts.
    pub(crate) fn ads_covered(&self, window: &mut Window, cx: &mut App) -> bool {
        gpui_kit::base::GlobalState::is_in_deferred_context(cx)
            || self.navigation.popover.is_some()
            || self.overlays.tasks.is_some()
            || self.rooms.outro_open()
            || self.crashes.shown().is_some()
            || self.account.ban.is_some()
            || self.overlays.moving.is_some()
            || self.overlays.found_data.is_some()
            || self.overlays.email_login.is_some()
            || self.overlays.dropping
            || window.has_active_dialog(cx)
            || window.has_active_sheet(cx)
    }

    /// Nobody signed in sees ads until their support status is known.
    pub(crate) fn ads_allowed(&self) -> bool {
        self.ads.on()
            && (self.account.session.is_none()
                || matches!(&self.store_page.me, Load::Ready(me) if me.sees_ads()))
    }

    fn ad_uid(&self) -> Option<&str> {
        match &self.store_page.me {
            Load::Ready(me) => me.ad_uid.as_deref(),
            _ => None,
        }
    }

    pub(crate) fn ad_fits(unit: Unit, width: f32) -> bool {
        width * crate::ui::scale::current() >= f32::from(unit.size().width)
    }

    fn ad_box(&self, unit: Unit, background: Hsla, p: Palette) -> Option<Div> {
        if !self.ads_allowed() {
            return None;
        }
        let slot = self.ads.slot(unit, background, self.ad_uid())?;
        Some(
            v_flex()
                .flex_shrink_0()
                .items_center()
                .gap(px(6.))
                .child(label(p))
                .child(slot),
        )
    }

    /// The width, in layout units, the news page's side column needs for its ad.
    pub(crate) fn ad_rail_width(&self) -> Option<f32> {
        self.ads_allowed()
            .then(|| f32::from(Unit::Home.size().width) / crate::ui::scale::current() + 2.)
    }

    /// Steps aside while the video is up, which floats over the page.
    pub(crate) fn ad_rail(&self, p: Palette) -> Option<AnyElement> {
        if self.ads.video.as_ref().is_some_and(|v| !v.closed) {
            return None;
        }
        Some(self.ad_box(Unit::Home, p.background, p)?.into_any_element())
    }

    /// The band across the top of a page `width` layout units wide: `unit` centred on the surface under its
    /// label. None for ad-free players, and on a page narrower than [`BAND_MIN`], so no gap is left either.
    pub(crate) fn ad_band(&self, unit: Unit, width: f32, p: Palette) -> Option<AnyElement> {
        if width < BAND_MIN || !Self::ad_fits(unit, width) {
            return None;
        }
        let ad = self
            .ad_box(unit, p.surface, p)
            .or_else(|| super::stand_in::stand_in(unit, p))?;
        Some(
            h_flex()
                .w_full()
                .flex_shrink_0()
                .justify_center()
                .py(px(12.))
                .bg(p.surface)
                .border_b_1()
                .border_color(p.border_variant)
                .child(ad)
                .into_any_element(),
        )
    }

    /// A banner centred in `width` layout units, when it fits.
    pub(crate) fn ad_banner(&self, unit: Unit, width: f32, p: Palette) -> Option<AnyElement> {
        if !Self::ad_fits(unit, width) {
            return None;
        }
        let ad = self
            .ad_box(unit, p.background, p)
            .or_else(|| super::stand_in::stand_in(unit, p))?;
        Some(h_flex().w_full().justify_center().child(ad).into_any_element())
    }

    /// The video from pressing Play until the game is running.
    pub(crate) fn ad_video(
        &mut self,
        state: &PlayState,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let starting = VIDEO_LIVE
            && matches!(
                state,
                PlayState::Preparing | PlayState::Building | PlayState::Launching
            );
        let starting = starting || std::env::var_os("SWOFTY_ADS_VIDEO").is_some_and(|v| v == "1");
        if !self.ads_allowed() || !starting {
            self.ads.video = None;
            return None;
        }
        let video = self.ads.video.get_or_insert_with(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(VIDEO_SKIP).await;
                this.update(cx, |_, cx| cx.notify()).ok();
            })
            .detach();
            AdVideo {
                since: Instant::now(),
                closed: false,
            }
        });
        if video.closed {
            return None;
        }
        let closable = video.since.elapsed() >= VIDEO_SKIP;
        let slot = self.ads.slot(Unit::Video, p.surface, self.ad_uid())?;
        let close = Button::new("ad-video-close")
            .ghost()
            .tap_sm()
            .icon(IconName::X)
            .disabled(!closable)
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some(video) = &mut this.ads.video {
                    video.closed = true;
                }
                cx.notify();
            }));
        Some(
            v_flex()
                .absolute()
                .right(px(16.))
                .bottom(px(crate::shell::play_bar::HEIGHT + 16.))
                .p(px(8.))
                .gap(px(6.))
                .rounded(px(10.))
                .border_1()
                .border_color(p.border)
                .bg(p.surface)
                .shadow_lg()
                .child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .child(label(p))
                        .child(close),
                )
                .child(slot)
                .into_any_element(),
        )
    }
}
