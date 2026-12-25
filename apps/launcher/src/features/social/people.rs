//! People shown in rooms, room lists and careers: a small picture and a name that open the profile, a card on
//! hover, and friends marked in the Friends colour.

use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Disableable, Icon, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::online::multiplayer::types::{CareerMember, MemberState, RoomPlayer};
use swofty_core::social::{RoomUser, UserCard, mock};
use swofty_i18n::tr;

use super::profile::PersonAction;
use crate::shell::Shell;
use crate::ui::scale::{font_px, px};
use crate::ui::theme::Palette;

/// How many pictures a stack shows before the count of the rest.
pub(crate) const STACK_MAX: usize = 6;
/// How many names a line names before the count of the rest.
pub(crate) const NAMES_MAX: usize = 3;
const STACK_FACE: f32 = 20.;
const CARD_FACE: f32 = 40.;

/// Someone a room, a room list or a career shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Person {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) avatar: Option<String>,
    pub(crate) host: bool,
    /// The server says they are the player's friend.
    pub(crate) friend: bool,
    pub(crate) me: bool,
}

impl From<&RoomPlayer> for Person {
    fn from(p: &RoomPlayer) -> Self {
        Self {
            id: p.id.clone(),
            name: p.name.clone(),
            avatar: p.avatar.clone(),
            host: p.host,
            friend: p.friend,
            me: false,
        }
    }
}

impl From<&MemberState> for Person {
    fn from(m: &MemberState) -> Self {
        Self {
            id: m.id.clone(),
            name: m.name.clone(),
            avatar: m.avatar.clone(),
            host: m.host,
            friend: false,
            me: m.me,
        }
    }
}

impl From<&CareerMember> for Person {
    fn from(m: &CareerMember) -> Self {
        Self {
            id: m.user_id.clone(),
            name: m.name.clone(),
            avatar: m.avatar.clone(),
            ..Self::default()
        }
    }
}

impl From<&RoomUser> for Person {
    fn from(u: &RoomUser) -> Self {
        Self {
            id: u.id.clone(),
            name: u.name.clone(),
            avatar: u.avatar.clone(),
            host: u.host,
            ..Self::default()
        }
    }
}

/// Puts the host first, then the people `friend` says are friends, each group keeping its order.
pub(crate) fn host_then_friends(people: &mut [Person], friend: impl Fn(&Person) -> bool) {
    people.sort_by_key(|x| (!x.host, !friend(x)));
}

/// "+n" for the people of `total` past the first `shown`.
pub(crate) fn rest(total: usize, shown: usize) -> Option<String> {
    (total > shown).then(|| format!("+{}", total - shown))
}

/// The small card that shows over someone's picture or name: who they are, and the way to their profile or to
/// a friend request.
#[derive(Clone)]
pub(crate) struct PersonCard {
    id: String,
    name: String,
    handle: Option<String>,
    face: Option<Arc<Image>>,
    friend: bool,
    me: bool,
    requested: bool,
    shell: WeakEntity<Shell>,
}

impl Render for PersonCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = crate::ui::theme::palette(cx);
        let action = if self.me {
            None
        } else if self.friend {
            Some(
                h_flex()
                    .h(px(24.))
                    .px(px(8.))
                    .gap(px(4.))
                    .items_center()
                    .rounded(px(6.))
                    .bg(p.tab_friends.opacity(0.14))
                    .text_size(font_px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(p.tab_friends)
                    .child(Icon::new(IconName::UserCheck).size(px(13.)))
                    .child(tr("Friends"))
                    .into_any_element(),
            )
        } else {
            Some(
                Button::new("person-card-add")
                    .outline()
                    .xsmall()
                    .icon(if self.requested {
                        IconName::Check
                    } else {
                        IconName::UserPlus
                    })
                    .label(if self.requested {
                        tr("Requested")
                    } else {
                        tr("Add friend")
                    })
                    .disabled(self.requested)
                    .on_click(cx.listener(|this, _, _, cx| {
                        let user = this.id.clone();
                        this.shell
                            .update(cx, |s, cx| s.person_act(user, PersonAction::Add, cx))
                            .ok();
                        this.requested = true;
                        cx.notify();
                    }))
                    .into_any_element(),
            )
        };
        v_flex()
            .w(px(232.))
            .p(px(12.))
            .gap(px(10.))
            .rounded(px(8.))
            .border_1()
            .border_color(p.border)
            .bg(p.elevated)
            .shadow_lg()
            .child(
                h_flex()
                    .gap(px(10.))
                    .items_center()
                    .child(crate::ui::face(
                        self.face.as_ref(),
                        &self.id,
                        &self.name,
                        CARD_FACE,
                        p,
                    ))
                    .child(
                        v_flex()
                            .min_w_0()
                            .child(
                                h_flex()
                                    .gap(px(4.))
                                    .items_center()
                                    .text_size(font_px(14.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(if self.friend { p.tab_friends } else { p.text })
                                    .child(div().min_w_0().truncate().child(self.name.clone()))
                                    .when(self.friend, |d| {
                                        d.child(Icon::new(IconName::UserCheck).size(px(13.)))
                                    }),
                            )
                            .children(self.handle.as_ref().map(|h| {
                                div()
                                    .text_size(font_px(12.))
                                    .text_color(p.text_muted)
                                    .truncate()
                                    .child(format!("@{h}"))
                            })),
                    ),
            )
            .child(
                h_flex()
                    .flex_wrap()
                    .gap(px(6.))
                    .items_center()
                    .children(action)
                    .child(div().flex_1())
                    .child(
                        Button::new("person-card-open")
                            .ghost()
                            .xsmall()
                            .label(tr("View profile"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                let target = (!this.me).then(|| this.id.clone());
                                this.shell.update(cx, |s, cx| s.open_profile(target, cx)).ok();
                            })),
                    ),
            )
    }
}

impl Shell {
    /// Whether `who` is one of the player's friends: the server says so, or the friends list has them.
    pub(crate) fn person_friend(&self, who: &Person) -> bool {
        !who.me && (who.friend || self.is_friend(&who.id))
    }

    /// The card the launcher knows for `id`: a friend's, a loaded profile's, the player's own, or a debug build's
    /// made-up one.
    pub(crate) fn known_card(&self, id: &str) -> Option<UserCard> {
        let data = &self.social.data;
        data.friend(id)
            .map(|f| f.user.clone())
            .or_else(|| data.profiles.get(id).map(|p| p.user.clone()))
            .or_else(|| {
                data.me
                    .as_ref()
                    .filter(|p| p.user.id == id)
                    .map(|p| p.user.clone())
            })
            .or_else(|| super::mock().then(|| mock::card(id)).flatten())
    }

    fn person_card(&self, who: &Person, cx: &mut Context<Self>) -> PersonCard {
        let known = self.known_card(&who.id);
        PersonCard {
            id: who.id.clone(),
            name: who.name.clone(),
            handle: known.map(|c| c.handle).filter(|h| !h.is_empty()),
            face: who.avatar.as_deref().and_then(|u| self.fetched_image(u)),
            friend: self.person_friend(who),
            me: who.me,
            requested: self.social.invites.requested(&who.id)
                || self.social.data.outgoing.iter().any(|r| r.user.id == who.id),
            shell: cx.entity().downgrade(),
        }
    }

    /// `who`'s name at `size`: opens their profile and shows their card on hover; a friend's is in the Friends
    /// colour with a tick, anyone else's in `colour`.
    pub(crate) fn person_name(
        &self,
        key: &str,
        who: &Person,
        (size, colour): (f32, Hsla),
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let friend = self.person_friend(who);
        let card = self.person_card(who, cx);
        let target = (!who.me).then(|| who.id.clone());
        h_flex()
            .id(SharedString::from(format!("{key}-name-{}", who.id)))
            .min_w_0()
            .gap(px(4.))
            .items_center()
            .cursor_pointer()
            .text_size(font_px(size))
            .text_color(if friend { p.tab_friends } else { colour })
            .hover(|s| s.underline())
            .child(div().min_w_0().truncate().child(who.name.clone()))
            .when(friend, |d| {
                d.child(
                    Icon::new(IconName::UserCheck)
                        .size(px(size - 1.))
                        .text_color(p.tab_friends),
                )
            })
            .hoverable_tooltip(move |_, cx| cx.new(|_| card.clone()).into())
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.open_profile(target.clone(), cx);
            }))
    }

    /// `who`'s round picture at `size`: opens their profile and shows their card on hover.
    pub(crate) fn person_avatar(
        &self,
        key: &str,
        who: &Person,
        size: f32,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let card = self.person_card(who, cx);
        let face = crate::ui::face(card.face.as_ref(), &who.id, &who.name, size, p);
        let target = (!who.me).then(|| who.id.clone());
        div()
            .id(SharedString::from(format!("{key}-face-{}", who.id)))
            .flex_shrink_0()
            .rounded_full()
            .cursor_pointer()
            .child(face)
            .hoverable_tooltip(move |_, cx| cx.new(|_| card.clone()).into())
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.open_profile(target.clone(), cx);
            }))
    }

    /// Up to [`STACK_MAX`] small overlapping pictures of `people`, then how many more; `ring` is the colour
    /// behind them.
    pub(crate) fn people_stack(
        &self,
        key: &str,
        people: &[Person],
        ring: Hsla,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        self.people_faces(key, people, STACK_FACE, ring, p, cx)
    }

    /// [`Shell::people_stack`] with pictures `size` across.
    pub(crate) fn people_faces(
        &self,
        key: &str,
        people: &[Person],
        size: f32,
        ring: Hsla,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        h_flex()
            .flex_shrink_0()
            .items_center()
            .children(people.iter().take(STACK_MAX).enumerate().map(|(i, who)| {
                div()
                    .when(i > 0, |d| d.ml(px(-size * 0.3)))
                    .rounded_full()
                    .border_2()
                    .border_color(ring)
                    .child(self.person_avatar(key, who, size, p, cx))
            }))
            .children(rest(people.len(), STACK_MAX).map(|more| {
                div()
                    .ml(px(-size * 0.3))
                    .rounded_full()
                    .border_2()
                    .border_color(ring)
                    .child(
                        div()
                            .size(px(size))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(p.elevated)
                            .text_size(font_px(size * 0.45))
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.text_muted)
                            .child(more),
                    )
            }))
    }

    /// Up to [`NAMES_MAX`] of `people`'s names in a line, each one clickable and the host's marked, then how many
    /// more.
    pub(crate) fn people_names(
        &self,
        key: &str,
        people: &[Person],
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        h_flex()
            .min_w_0()
            .overflow_hidden()
            .items_center()
            .text_size(font_px(12.))
            .text_color(p.text_muted)
            .children(people.iter().take(NAMES_MAX).enumerate().map(|(i, who)| {
                h_flex()
                    .min_w_0()
                    .items_center()
                    .when(i > 0, |d| d.child(div().pr(px(4.)).child(",")))
                    .child(self.person_name(key, who, (12., p.text_muted), p, cx))
                    .when(who.host, |d| d.child(div().pl(px(3.)).child(tr("(host)"))))
            }))
            .children(rest(people.len(), NAMES_MAX).map(|more| div().pl(px(5.)).child(more)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn person(id: &str, host: bool) -> Person {
        Person {
            id: id.into(),
            name: id.into(),
            host,
            ..Person::default()
        }
    }

    #[test]
    fn the_host_comes_first_then_friends_in_their_order() {
        let mut people = vec![
            person("max", false),
            person("jordi", false),
            person("liam", true),
            person("kenji", false),
        ];
        host_then_friends(&mut people, |x| x.id == "jordi" || x.id == "kenji");
        let ids: Vec<&str> = people.iter().map(|x| x.id.as_str()).collect();
        assert_eq!(ids, ["liam", "jordi", "kenji", "max"]);
    }

    #[test]
    fn the_rest_is_counted_past_what_shows() {
        assert_eq!(rest(8, STACK_MAX).as_deref(), Some("+2"));
        assert_eq!(rest(4, NAMES_MAX).as_deref(), Some("+1"));
        assert_eq!(rest(3, NAMES_MAX), None);
    }
}
