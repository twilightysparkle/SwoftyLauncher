//! "Recently played with": the people from the player's multiplayer rooms, from the server's list with this
//! session's rooms filling in, as the Add friend dialog and the Friends landing show them.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::social::clock;
use swofty_core::social::{Friendship, PlayedKind, RecentPlayer};
use swofty_i18n::{tr, trf};

use super::add_friend::Offer;
use super::session::now_ms;
use crate::shell::Shell;
use crate::ui::scale::{font_px, px};
use crate::ui::theme::Palette;

/// How many recent players the server is asked for.
pub(crate) const LIMIT: u32 = 20;

/// The list to show, newest first: the server's list with anyone this session met since it answered, the
/// server's entry winning for someone in both; only this session's rooms while the server hasn't answered.
pub(crate) fn merged(server: Option<&[RecentPlayer]>, session: &[RecentPlayer]) -> Vec<RecentPlayer> {
    let mut out: Vec<RecentPlayer> = server.unwrap_or_default().to_vec();
    out.extend(
        session
            .iter()
            .filter(|s| server.is_none_or(|list| list.iter().all(|p| p.user.id != s.user.id)))
            .cloned(),
    );
    out.sort_by_key(|p| std::cmp::Reverse(p.last_at));
    out
}

/// What a recent player's button offers: what the friend lists say, or the server's word when they know nothing.
pub(crate) fn offer_for(local: Offer, server: Friendship) -> Offer {
    match (local, server) {
        (Offer::Add, Friendship::Outgoing) => Offer::Requested,
        (Offer::Add, Friendship::Friends) => Offer::Friends,
        (local, _) => local,
    }
}

/// How long ago, on the local clock: "just now", "25 min ago", "2 h ago", "yesterday", "4 d ago".
pub(crate) fn ago(at_ms: i64, now_ms: i64, offset: i64) -> String {
    let mins = (now_ms - at_ms).max(0) / 60_000;
    let then = clock::at_offset(at_ms.div_euclid(1000), offset);
    let today = clock::at_offset(now_ms.div_euclid(1000), offset);
    match (mins, today.day - then.day) {
        (0, _) => tr("just now").to_owned(),
        (1..60, _) => trf!("{count} min ago", count = mins),
        (_, 0) => trf!("{count} h ago", count = mins / 60),
        (_, 1) => tr("yesterday").to_owned(),
        (_, days) => trf!("{count} d ago", count = days),
    }
}

/// The line under a recent player's name: "Raced in Sunday league · 2 h ago", "Co-op in 1990 career · yesterday".
pub(crate) fn played_line(player: &RecentPlayer, now_ms: i64, offset: i64) -> String {
    let when = ago(player.last_at, now_ms, offset);
    let room = player.room_name.trim();
    if player.shared_career() {
        let kind = super::format::shared_career();
        return match room.is_empty() {
            false => trf!("{kind} in {room} · {when}", kind = kind, room = room, when = when),
            true => trf!("{kind} · {when}", kind = kind, when = when),
        };
    }
    match (player.kind, room.is_empty()) {
        (PlayedKind::Race, false) => trf!("Raced in {room} · {when}", room = room, when = when),
        (PlayedKind::Coop | PlayedKind::SharedCareer, false) => {
            trf!("Co-op in {room} · {when}", room = room, when = when)
        }
        (PlayedKind::Race, true) => trf!("Raced together · {when}", when = when),
        (PlayedKind::Coop | PlayedKind::SharedCareer, true) => trf!("Co-op together · {when}", when = when),
    }
}

impl Shell {
    /// The recent players to show: the merged list without the player or anyone they blocked.
    pub(crate) fn social_recent(&self) -> Vec<RecentPlayer> {
        let d = &self.social.data;
        let me = d.me_id();
        merged(self.social.recent.as_deref(), &self.social.raced_with)
            .into_iter()
            .filter(|p| Some(p.user.id.as_str()) != me && d.blocked.iter().all(|b| b.id != p.user.id))
            .collect()
    }

    /// The "Recently played with" heading and list, at most `limit` rows, or the line saying how to fill it.
    pub(crate) fn recent_section(
        &self,
        key: &'static str,
        limit: usize,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let players = self.social_recent();
        let now = now_ms();
        let offset = clock::offset(now / 1000);
        v_flex()
            .gap(px(8.))
            .child(
                div()
                    .text_size(font_px(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.text_placeholder)
                    .child(tr("Recently played with").to_uppercase()),
            )
            .child(match players.is_empty() {
                true => div()
                    .py(px(6.))
                    .text_size(font_px(13.))
                    .text_color(p.text_muted)
                    .child(tr("Race with people in Multiplayer and they'll show up here"))
                    .into_any_element(),
                false => v_flex()
                    .rounded(px(10.))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.border_variant)
                    .children(players.iter().take(limit).enumerate().map(|(i, player)| {
                        self.recent_row(key, i, player, played_line(player, now, offset), p, cx)
                    }))
                    .into_any_element(),
            })
            .into_any_element()
    }

    fn recent_row(
        &self,
        key: &'static str,
        i: usize,
        player: &RecentPlayer,
        line: String,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let u = &player.user;
        let offer = offer_for(self.social_offer(u), player.friendship);
        h_flex()
            .px(px(14.))
            .py(px(10.))
            .gap(px(12.))
            .items_center()
            .when(i > 0, |d| d.border_t_1().border_color(p.border_variant))
            .child(self.social_face(u, 32., p))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        h_flex()
                            .gap(px(6.))
                            .items_baseline()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(font_px(14.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .truncate()
                                    .child(super::friends::display_name(u)),
                            )
                            .when(!u.handle.is_empty(), |d| {
                                d.child(
                                    div()
                                        .text_size(font_px(12.))
                                        .text_color(p.text_muted)
                                        .truncate()
                                        .child(format!("@{}", u.handle)),
                                )
                            }),
                    )
                    .child(
                        div()
                            .text_size(font_px(12.))
                            .text_color(p.text_placeholder)
                            .child(line),
                    ),
            )
            .child(self.social_offer_button(format!("{key}-{i}"), u, offer, cx))
    }
}
