//! The Friends page: the rail of requests and friends on the left, the open conversation (or the landing panel)
//! in the middle, and the friend's mini profile on the right.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::Input;
use gpui_kit::component::{Disableable, Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::game::GameId;
use swofty_core::online::server::sign_in::Ban;
use swofty_core::social::{Badge, Friend, FriendRequest, UserCard, clock};
use swofty_i18n::{tr, trf};

use super::format;
use super::invite::{InviteTo, game_invite_sent, takes_game_invites};
use super::session::now_secs;
use super::state::Load;
use crate::shell::Shell;
use crate::ui::EmptyState;
use crate::ui::scale::{Hit, font_px, px};
use crate::ui::theme::{Palette, palette};

const RAIL_W: f32 = 300.;
const PANEL_W: f32 = 280.;
/// The mini profile shows from this content width.
const PANEL_FROM: f32 = 1280.;
const ROW_FACE: f32 = 36.;

/// The rail's section header: small caps and a count.
fn section_head(label: &str, count: usize, p: Palette) -> impl IntoElement {
    div()
        .px(px(16.))
        .pt(px(16.))
        .pb(px(6.))
        .text_size(font_px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.text_placeholder)
        .child(format!("{} · {count}", label.to_uppercase()))
}

/// The name to show for someone: their display name, else their handle.
pub(super) fn display_name(user: &UserCard) -> String {
    if user.name.is_empty() {
        user.handle.clone()
    } else {
        user.name.clone()
    }
}

/// What the Friends page says under a ban: how long it lasts and why, as far as the server said.
pub(super) fn banned_line(ban: &Ban, now: i64, offset: i64) -> String {
    let ends = format::ends(ban.until, now, offset).map(|ends| trf!("Banned {ends}.", ends = ends));
    let reason = (!ban.reason.is_empty()).then(|| trf!("Reason: {reason}", reason = ban.reason));
    let line = [ends, reason].into_iter().flatten().collect::<Vec<_>>().join(" ");
    match line.is_empty() {
        true => tr("Friends, messages and invites are off while it lasts.").to_owned(),
        false => line,
    }
}

fn matches(user: &UserCard, query: &str) -> bool {
    query.is_empty() || user.name.to_lowercase().contains(query) || user.handle.to_lowercase().contains(query)
}

impl Shell {
    pub(crate) fn friends_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = palette(cx);
        let body = match self.social.load.clone() {
            Load::Ready => self.friends_ready(window, p, cx),
            Load::Loading => EmptyState::new(IconName::LoaderCircle, tr("Loading friends…"))
                .spinning()
                .into_any_element(),
            Load::Unavailable => EmptyState::new(IconName::Users, tr("Friends aren't available right now"))
                .body(tr("The server can't be reached, or it doesn't have friends yet."))
                .action(
                    Button::new("friends-retry")
                        .outline()
                        .icon(IconName::RefreshCw)
                        .label(tr("Retry"))
                        .on_click(cx.listener(|this, _, _, cx| this.social_retry_load(cx))),
                )
                .into_any_element(),
            Load::Banned(ban) if !ban.until.passed(now_secs()) => {
                EmptyState::new(IconName::CircleX, tr("Your account is banned"))
                    .body(banned_line(&ban, now_secs(), clock::offset(now_secs())))
                    .into_any_element()
            }
            Load::Off | Load::Banned(_) => EmptyState::new(IconName::Users, tr("Log in to see your friends"))
                .body(tr("Add friends, chat and invite them to rooms."))
                .action(
                    Button::new("friends-log-in")
                        .primary()
                        .icon(IconName::LogIn)
                        .label(tr("Log in"))
                        .on_click(cx.listener(|this, _, _, cx| this.open_login_sheet(cx))),
                )
                .into_any_element(),
        };
        div()
            .id("friends-page")
            .size_full()
            .flex()
            .on_mouse_move(cx.listener(|this, _, _, cx| this.social_input(cx)))
            .child(body)
            .into_any_element()
    }

    fn friends_ready(&mut self, _: &mut Window, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let selected = self
            .social
            .selected
            .as_ref()
            .and_then(|id| self.social.data.friend(id))
            .cloned();
        let centre = match &selected {
            Some(friend) => self.conversation_view(friend, p, cx),
            None => self.friends_landing(p, cx),
        };
        let wide = self.layout.content_width >= PANEL_FROM;
        h_flex()
            .size_full()
            .items_start()
            .child(self.friends_rail(p, cx))
            .child(centre)
            .when_some(selected.filter(|_| wide), |d, friend| {
                d.child(self.mini_profile(&friend, p, cx))
            })
            .into_any_element()
    }

    fn friends_rail(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let query = self.social.ui.search.read(cx).value().trim().to_lowercase();
        let d = &self.social.data;
        let shown = self.games.active;
        let incoming: Vec<&FriendRequest> = d.incoming.iter().filter(|r| matches(&r.user, &query)).collect();
        let outgoing: Vec<&FriendRequest> = d.outgoing.iter().filter(|r| matches(&r.user, &query)).collect();
        let (playing, online) = d.by_game(shown);
        let playing: Vec<&Friend> = playing.into_iter().filter(|f| matches(&f.user, &query)).collect();
        let online: Vec<&Friend> = online.into_iter().filter(|f| matches(&f.user, &query)).collect();
        let offline: Vec<&Friend> = d
            .offline()
            .into_iter()
            .filter(|f| matches(&f.user, &query))
            .collect();
        let nobody = d.friends.is_empty() && d.incoming.is_empty() && d.outgoing.is_empty();
        let requests = incoming.len() + outgoing.len();
        let now = now_secs();
        let list = v_flex()
            .pb(px(16.))
            .when(requests > 0, |l| {
                l.child(section_head(tr("Requests"), requests, p))
                    .children(incoming.iter().map(|r| self.request_row(r, true, now, p, cx)))
                    .children(outgoing.iter().map(|r| self.request_row(r, false, now, p, cx)))
            })
            .when(!playing.is_empty(), |l| {
                l.child(section_head(
                    &trf!("Playing {game}", game = shown.info().name),
                    playing.len(),
                    p,
                ))
                .children(playing.iter().map(|f| self.friend_row(f, false, now, p, cx)))
            })
            .when(!online.is_empty(), |l| {
                l.child(section_head(tr("Online"), online.len(), p))
                    .children(online.iter().map(|f| self.friend_row(f, false, now, p, cx)))
            })
            .when(!offline.is_empty(), |l| {
                l.child(section_head(tr("Offline"), offline.len(), p))
                    .children(offline.iter().map(|f| self.friend_row(f, true, now, p, cx)))
            });
        v_flex()
            .w(px(RAIL_W))
            .flex_shrink_0()
            .h_full()
            .bg(p.chrome)
            .border_r_1()
            .border_color(p.border_variant)
            .child(
                v_flex()
                    .flex_shrink_0()
                    .p(px(12.))
                    .gap(px(8.))
                    .child(
                        Input::new(&self.social.ui.search).prefix(
                            Icon::new(IconName::Search)
                                .size(px(14.))
                                .text_color(p.text_placeholder),
                        ),
                    )
                    .child(
                        Button::new("friends-add")
                            .outline()
                            .w_full()
                            .icon(IconName::UserPlus)
                            .label(tr("Add friend"))
                            .text_color(p.accent_hover)
                            .on_click(cx.listener(|this, _, window, cx| this.social_open_add(window, cx))),
                    ),
            )
            .child(match nobody {
                true => v_flex()
                    .flex_1()
                    .child(EmptyState::new(IconName::Users, tr("No friends yet")).body(
                        match self.games.active {
                            GameId::F1_25 => tr("Add friends by their username to chat and race together."),
                            GameId::F1Manager24 => {
                                tr("Add friends by their username to chat and see who's managing a team.")
                            }
                            _ => tr("Add friends by their username to chat and play together."),
                        },
                    ))
                    .into_any_element(),
                false => div()
                    .id("friends-rail")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.social.ui.rail)
                    .child(list)
                    .into_any_element(),
            })
    }

    fn request_row(
        &self,
        r: &FriendRequest,
        incoming: bool,
        now: i64,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let id = r.id.clone();
        let line = match incoming {
            true => trf!("Wants to be friends · {ago}", ago = format::short_ago(r.at, now)),
            false => tr("Sent").to_owned(),
        };
        let target = r.user.id.clone();
        h_flex()
            .id(SharedString::from(format!("request-{}", r.id)))
            .mx(px(8.))
            .px(px(8.))
            .py(px(6.))
            .gap(px(10.))
            .items_center()
            .rounded(px(6.))
            .cursor_pointer()
            .hover(|s| s.bg(p.hover))
            .on_click(cx.listener(move |this, _, _, cx| this.social_view_profile(&target, cx)))
            .child(self.social_face(&r.user, ROW_FACE, p))
            .child(name_lines(&r.user.name, &line, p))
            .children(incoming.then(|| {
                let accept = id.clone();
                Button::new(SharedString::from(format!("accept-{id}")))
                    .ghost()
                    .tap_sm()
                    .icon(Icon::new(IconName::Check).text_color(p.success))
                    .tooltip(tr("Accept"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.social.accept_request(&accept, cx);
                    }))
            }))
            .child({
                let decline = id.clone();
                Button::new(SharedString::from(format!("decline-{id}")))
                    .ghost()
                    .tap_sm()
                    .icon(IconName::X)
                    .tooltip(if incoming { tr("Decline") } else { tr("Cancel") })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        if incoming {
                            this.social.decline_request(&decline, cx);
                        } else {
                            this.social_cancel(&decline, cx);
                        }
                    }))
            })
    }

    fn friend_row(
        &self,
        f: &Friend,
        dim: bool,
        now: i64,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let id = f.user.id.clone();
        let selected = self.social.selected.as_deref() == Some(id.as_str());
        let group = SharedString::from(format!("friend-{id}"));
        let open = id.clone();
        let message = id.clone();
        h_flex()
            .id(group.clone())
            .group(group.clone())
            .relative()
            .mx(px(8.))
            .px(px(8.))
            .py(px(6.))
            .gap(px(10.))
            .items_center()
            .rounded(px(6.))
            .cursor_pointer()
            .when(selected, |d| d.bg(p.selected))
            .when(!selected, |d| d.hover(|s| s.bg(p.hover)))
            .on_click(cx.listener(move |this, _, window, cx| this.social_select(&open, window, cx)))
            .child(div().when(dim, |d| d.opacity(0.55)).child(self.social_face_dot(
                &f.user,
                ROW_FACE,
                if selected { p.selected } else { p.chrome },
                p,
            )))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .when(dim, |d| d.opacity(0.6))
                    .child(name_lines(&f.user.name, &format::status_line(&f.user, now), p)),
            )
            .when(f.unread > 0, |d| {
                d.child(
                    div()
                        .group_hover(group.clone(), |s| s.invisible())
                        .px(px(6.))
                        .min_w(px(20.))
                        .h(px(18.))
                        .rounded(px(9.))
                        .bg(p.accent)
                        .text_color(p.on_accent)
                        .text_size(font_px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(f.unread.to_string()),
                )
            })
            .child(
                div()
                    .absolute()
                    .right(px(16.))
                    .invisible()
                    .group_hover(group, |s| s.visible())
                    .child(
                        Button::new(SharedString::from(format!("message-{id}")))
                            .ghost()
                            .tap_sm()
                            .icon(IconName::MessageCircle)
                            .tooltip(tr("Message"))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.social_select(&message, window, cx);
                            })),
                    ),
            )
    }

    fn friends_landing(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let shown = self.games.active;
        let handle = self
            .social
            .data
            .me
            .as_ref()
            .map(|m| m.user.handle.clone())
            .unwrap_or_default();
        let copied = self
            .social
            .ui
            .copied
            .is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(2));
        v_flex()
            .id("friends-landing")
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .child(
                v_flex()
                    .w_full()
                    .max_w(px(640.))
                    .mx_auto()
                    .px(px(28.))
                    .py(px(36.))
                    .gap(px(20.))
                    .child(
                        v_flex()
                            .gap(px(6.))
                            .child(
                                div()
                                    .text_size(font_px(22.))
                                    .font_weight(FontWeight::BOLD)
                                    .child(tr("Your friends")),
                            )
                            .child(div().text_size(font_px(13.)).text_color(p.text_muted).child(trf!(
                                "Everyone you added, in every game. Friends playing {game} show first.",
                                game = shown.info().name
                            ))),
                    )
                    .child(
                        h_flex()
                            .p(px(16.))
                            .gap(px(14.))
                            .items_center()
                            .rounded(px(10.))
                            .bg(p.surface)
                            .border_1()
                            .border_color(p.border_variant)
                            .child(
                                h_flex()
                                    .id("friends-own-card")
                                    .flex_1()
                                    .min_w_0()
                                    .gap(px(14.))
                                    .items_center()
                                    .cursor_pointer()
                                    .children(
                                        self.social
                                            .data
                                            .me
                                            .as_ref()
                                            .map(|m| self.social_face(&m.user, 44., p)),
                                    )
                                    .child(
                                        v_flex()
                                            .flex_1()
                                            .min_w_0()
                                            .gap(px(2.))
                                            .child(
                                                div()
                                                    .text_size(font_px(15.))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .child(format!("@{handle}")),
                                            )
                                            .child(
                                                div().text_size(font_px(13.)).text_color(p.text_muted).child(
                                                    trf!(
                                                        "Friends can add you with @{handle}",
                                                        handle = handle.clone()
                                                    ),
                                                ),
                                            ),
                                    )
                                    .on_click(cx.listener(|this, _, _, cx| this.open_profile(None, cx))),
                            )
                            .child(
                                Button::new("friends-copy-handle")
                                    .outline()
                                    .tap_sm()
                                    .icon(if copied { IconName::Check } else { IconName::Copy })
                                    .label(if copied { tr("Copied") } else { tr("Copy") })
                                    .on_click(cx.listener(|this, _, _, cx| this.social_copy_handle(cx))),
                            ),
                    )
                    .child(match shown {
                        GameId::F1_25 => self.recent_section("landing-recent", 8, p, cx),
                        game => self.play_together(game, p, cx),
                    }),
            )
            .into_any_element()
    }

    /// "Play <game> together": the friends online now, those in the game first, each with Invite when the game
    /// takes game invites (else headed "Online", with no Invite), or the line saying nobody is.
    fn play_together(&self, game: GameId, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let (playing, rest) = self.social.data.by_game(game);
        let friends: Vec<&Friend> = playing.into_iter().chain(rest).collect();
        let now = now_secs();
        let at = std::time::Instant::now();
        let to = InviteTo::Game(game);
        let invites = takes_game_invites(game);
        let rows: Vec<AnyElement> = friends
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let u = &f.user;
                let sent = self.social.invites.invited(&u.id, &to, at);
                let failed = self.social.invites.failed(&u.id, &to).map(str::to_owned);
                let (friend, open) = (u.id.clone(), u.id.clone());
                h_flex()
                    .id(SharedString::from(format!("play-together-{}", u.id)))
                    .px(px(14.))
                    .py(px(10.))
                    .gap(px(12.))
                    .items_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(p.hover))
                    .when(i > 0, |d| d.border_t_1().border_color(p.border_variant))
                    .on_click(cx.listener(move |this, _, window, cx| this.social_select(&open, window, cx)))
                    .child(self.social_face_dot(u, 32., p.surface, p))
                    .child(name_lines(&display_name(u), &format::status_line(u, now), p))
                    .children(failed.map(|why| {
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(font_px(12.))
                            .text_color(p.warning)
                            .child(why)
                    }))
                    .when(invites, |row| {
                        row.child(
                            Button::new(SharedString::from(format!("play-invite-{}", u.id)))
                                .when_else(sent, |b| b.ghost().icon(IconName::Check), |b| b.primary())
                                .tap_sm()
                                .label(if sent { tr("Invited") } else { tr("Invite") })
                                .disabled(sent)
                                .when(sent, |b| b.tooltip(game_invite_sent(game)))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.invite_to_game(friend.clone(), game, cx);
                                })),
                        )
                    })
                    .into_any_element()
            })
            .collect();
        v_flex()
            .gap(px(8.))
            .child(
                div()
                    .text_size(font_px(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.text_placeholder)
                    .child(match invites {
                        true => trf!("Play {game} together", game = game.info().name).to_uppercase(),
                        false => tr("Online").to_uppercase(),
                    }),
            )
            .child(match rows.is_empty() {
                true => div()
                    .py(px(6.))
                    .text_size(font_px(13.))
                    .text_color(p.text_muted)
                    .child(tr("None of your friends are online right now."))
                    .into_any_element(),
                false => v_flex()
                    .rounded(px(10.))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.border_variant)
                    .overflow_hidden()
                    .children(rows)
                    .into_any_element(),
            })
            .into_any_element()
    }

    fn mini_profile(&self, f: &Friend, p: Palette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let user = &f.user;
        let profile = self.social.data.profiles.get(&user.id);
        let id = user.id.clone();
        let fact = |label: &'static str, value: String| {
            v_flex()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(font_px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text_placeholder)
                        .child(label.to_uppercase()),
                )
                .child(div().text_size(font_px(13.)).child(value))
        };
        v_flex()
            .id("mini-profile")
            .w(px(PANEL_W))
            .flex_shrink_0()
            .h_full()
            .overflow_y_scroll()
            .bg(p.chrome)
            .border_l_1()
            .border_color(p.border_variant)
            .child(
                self.banner_fill(&super::profile::Banner::of(user, p), None, p)
                    .h(px(72.))
                    .w_full()
                    .flex_shrink_0(),
            )
            .child(
                v_flex()
                    .px(px(16.))
                    .mt(px(-34.))
                    .gap(px(12.))
                    .child(
                        div()
                            .size(px(68.))
                            .rounded_full()
                            .border(px(4.))
                            .border_color(p.chrome)
                            .bg(p.chrome)
                            .child(self.social_face_dot(user, 60., p.chrome, p)),
                    )
                    .child(
                        v_flex()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(font_px(17.))
                                    .font_weight(FontWeight::BOLD)
                                    .child(user.name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(font_px(13.))
                                    .text_color(p.text_muted)
                                    .child(format!("@{}", user.handle)),
                            ),
                    )
                    .when(!user.badges.is_empty(), |d| {
                        d.child(
                            h_flex()
                                .gap(px(6.))
                                .flex_wrap()
                                .children(user.badges.iter().filter_map(|b| badge_chip(*b, p))),
                        )
                    })
                    .when_some(profile.filter(|pr| !pr.bio.is_empty()), |d, pr| {
                        d.child(fact(tr("About"), pr.bio.clone()))
                    })
                    .when_some(
                        profile
                            .and_then(|pr| pr.team.clone())
                            .filter(|_| self.games.active == GameId::F1_25),
                        |d, team| d.child(fact(tr("Favourite team"), team_name(&team))),
                    )
                    .when_some(profile.filter(|pr| pr.mutual > 0), |d, pr| {
                        d.child(fact(
                            tr("Mutual friends"),
                            trf!("{count} mutual friends", count = pr.mutual),
                        ))
                    })
                    .child(fact(tr("Friends since"), friends_since(f.since)))
                    .child(
                        Button::new("mini-view-profile")
                            .outline()
                            .w_full()
                            .label(tr("View full profile"))
                            .on_click(cx.listener(move |this, _, _, cx| this.social_view_profile(&id, cx))),
                    ),
            )
            .child(div().h(px(16.)))
    }
}

fn name_lines(name: &str, line: &str, p: Palette) -> impl IntoElement {
    v_flex()
        .flex_1()
        .min_w_0()
        .child(
            div()
                .text_size(font_px(14.))
                .font_weight(FontWeight::MEDIUM)
                .truncate()
                .child(name.to_owned()),
        )
        .child(
            div()
                .text_size(font_px(12.))
                .text_color(p.text_muted)
                .truncate()
                .child(line.to_owned()),
        )
}

pub(crate) fn badge_chip(badge: Badge, p: Palette) -> Option<impl IntoElement> {
    let (label, color) = match badge {
        Badge::Staff => (tr("Staff"), p.error),
        Badge::Supporter => (tr("Supporter ♥"), p.tab_store),
        Badge::Creator => (tr("Addon Creator"), p.accent_hover),
        Badge::Other => return None,
    };
    Some(
        div()
            .px(px(8.))
            .py(px(2.))
            .rounded(px(999.))
            .bg(color.opacity(0.14))
            .border_1()
            .border_color(color.opacity(0.4))
            .text_size(font_px(11.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(color)
            .child(label),
    )
}

/// The name of one of the ten 2025 teams by its key.
pub(crate) fn team_name(key: &str) -> String {
    match key {
        "alpine" => "Alpine",
        "aston_martin" => "Aston Martin",
        "ferrari" => "Ferrari",
        "haas" => "Haas",
        "kick_sauber" => "Kick Sauber",
        "mclaren" => "McLaren",
        "mercedes" => "Mercedes",
        "racing_bulls" => "Racing Bulls",
        "red_bull" => "Red Bull Racing",
        "williams" => "Williams",
        other => other,
    }
    .to_owned()
}

fn friends_since(since: i64) -> String {
    if since <= 0 {
        return String::new();
    }
    let local = swofty_core::social::clock::local(since);
    format::month_year(local)
}
