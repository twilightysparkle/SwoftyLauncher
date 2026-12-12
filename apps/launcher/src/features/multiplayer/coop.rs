//! The Co-op page's list: the two ways into a career room and the player's saved careers. What it says is worked
//! out in [`super::career`].

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Disableable, Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::online::multiplayer::types::Career;
use swofty_i18n::{tr, trf};

use super::career::{Listing, Offer, Pick, career_meta, career_title, outdated_lines, partner, pickable};
use super::rooms::{action_card, list_loading, list_note};
use crate::features::social::people::Person;
use crate::shell::{Page, Shell};
use crate::ui::format::capitalised;
use crate::ui::scale::{Hit, px};
use crate::ui::theme::Palette;
use crate::ui::{Callout, EmptyState, badge};

impl Shell {
    /// Opens the Co-op page with career `id` marked in its list, once the list has it; one it doesn't list just
    /// opens the page.
    pub(crate) fn open_coop_career(&mut self, id: String, cx: &mut Context<Self>) {
        self.rooms.careers.focus = Some(id);
        self.open_page(Page::Coop, cx);
        if self.navigation.page != Page::Coop {
            self.rooms.careers.focus = None;
        }
    }

    /// The Co-op page for a player Co-op isn't on for yet.
    pub(crate) fn coop_locked(&self) -> AnyElement {
        v_flex()
            .size_full()
            .child(EmptyState::new(IconName::Handshake, tr("Co-op is rolling out in waves"))
            .body(tr(
                "Two Player Career is on for some players while we test it. It shows up here as soon as it's on \
                 for your account.",
            )))
            .into_any_element()
    }

    /// The Co-op page's main column: starting a career and joining a partner's by its invite code, and the
    /// player's careers.
    pub(crate) fn coop_column(&mut self, width: f32, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        self.rooms.careers.settle_focus();
        let careers = &self.rooms.careers;
        let listing = careers.listing();
        let title = match &listing {
            Listing::Careers(list) => trf!("YOUR CAREERS \u{00b7} {count}", count = list.len()),
            _ => tr("YOUR CAREERS").to_owned(),
        };
        let head = self
            .section_head(title, p)
            .child(div().flex_1())
            .when(width >= 900., |d| d.child(self.game_status(p)));
        // In a race room the page offers no room of its own: the strip says where the player is.
        let elsewhere = self.room_home().is_some_and(|home| home != Page::Coop);
        let error = self.rooms.error_on(Page::Coop);
        let refused = careers.refused.as_deref().map(capitalised);
        // A read or a delete that failed with careers listed says why under them.
        let failed = match listing {
            Listing::Careers(_) => careers.error.as_deref().map(capitalised),
            _ => None,
        };
        v_flex()
            .gap(px(12.))
            .child(self.coop_addons_banner(p, cx))
            .children(self.room_strip(Page::Coop, p, cx))
            .when(!elsewhere, |d| d.child(self.coop_actions(p, cx)))
            .when_some(self.rooms.notice.clone(), |d, n| {
                d.child(div().text_size(px(13.)).text_color(p.text_muted).child(n))
            })
            .children(refused.map(Callout::error))
            .when_some(error, |d, e| {
                d.child(div().text_size(px(13.)).text_color(p.error).child(e))
            })
            .child(
                v_flex()
                    .gap(px(8.))
                    .child(head)
                    .child(self.coop_list(elsewhere, p, cx))
                    .children(failed.map(Callout::error)),
            )
            .into_any_element()
    }

    /// The banner at the top of the Co-op page, which opens the Addon Browser on the addons that work in Co-op
    /// careers.
    fn coop_addons_banner(&self, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let tint = p.tab_trial;
        h_flex()
            .id("coop-addons-banner")
            .relative()
            .flex_shrink_0()
            .w_full()
            .min_h(px(116.))
            .px(px(24.))
            .py(px(20.))
            .gap(px(18.))
            .items_center()
            .rounded(px(10.))
            .overflow_hidden()
            .border_1()
            .border_color(tint.opacity(0.35))
            .bg(p.surface.blend(tint.opacity(0.14)))
            .cursor_pointer()
            .hover(move |s| {
                s.bg(p.surface.blend(tint.opacity(0.2)))
                    .border_color(tint.opacity(0.6))
            })
            .on_click(cx.listener(|this, _, _, cx| this.show_coop_addons(cx)))
            .child(
                div().absolute().top(px(-30.)).right(px(-18.)).child(
                    Icon::new(IconName::Users)
                        .size(px(170.))
                        .text_color(tint.opacity(0.1)),
                ),
            )
            .child(
                div()
                    .size(px(64.))
                    .flex_shrink_0()
                    .rounded(px(16.))
                    .bg(tint.opacity(0.18))
                    .border_1()
                    .border_color(tint.opacity(0.4))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(Icon::new(IconName::Package).size(px(30.)).text_color(tint)),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(3.))
                    .child(
                        h_flex()
                            .gap(px(6.))
                            .items_center()
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tint)
                            .child(Icon::new(IconName::Users).size(px(13.)))
                            .child(tr("CO-OP ADDONS")),
                    )
                    .child(
                        div()
                            .text_size(px(20.))
                            .font_weight(FontWeight::BOLD)
                            .child(tr("Want to play Co-op with addons?")),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .line_height(px(18.))
                            .text_color(p.text_muted)
                            .child(tr(
                                "Addons marked Co-op work in Co-op careers, and your partner gets the same ones automatically.",
                            )),
                    ),
            )
            .child(
                Button::new("coop-addons-browse")
                    .primary()
                    .h(px(38.))
                    .px(px(16.))
                    .flex_shrink_0()
                    .icon(IconName::PackageSearch)
                    .label(tr("Browse Co-op addons"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.show_coop_addons(cx);
                    })),
            )
    }

    /// The two ways into a co-op room that aren't a saved career: starting a new career, and joining a
    /// partner's room by its code.
    fn coop_actions(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        // Neither is offered until the session module is known to open career rooms.
        let busy = self.rooms.occupied() || self.rooms.careers.offer() != Offer::Ready;
        h_flex()
            .gap(px(12.))
            .flex_wrap()
            .child(
                action_card(
                    "coop-new",
                    IconName::Plus,
                    tr("New career"),
                    None,
                    (true, busy),
                    p,
                )
                .on_click(cx.listener(|this, _, window, cx| this.coop_start(Pick::New, window, cx))),
            )
            .child(
                action_card(
                    "coop-code-open",
                    IconName::KeyRound,
                    tr("Join with code"),
                    None,
                    (false, busy),
                    p,
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    if this.rooms.careers.offer() == Offer::Ready {
                        this.room_open_code(window, cx);
                    }
                })),
            )
    }

    /// The player's careers, or what stands in for them: the first read, the room server's refusal in its own
    /// words, or that there are none yet. `elsewhere` is a player in a race room, who can't continue one now.
    fn coop_list(&self, elsewhere: bool, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let list = match self.rooms.careers.listing() {
            Listing::Loading => return list_loading(tr("Loading careers\u{2026}"), p),
            Listing::Outdated => {
                let [title, body] = outdated_lines();
                return list_note(IconName::Lock, title.to_owned(), body, p);
            }
            Listing::Refused(why) => {
                return list_note(
                    IconName::Lock,
                    capitalised(why),
                    tr("The page asks again by itself, and when you press Refresh."),
                    p,
                );
            }
            Listing::Empty => {
                return list_note(
                    IconName::Trophy,
                    tr("No careers yet").to_owned(),
                    tr("Start a new career, or join your partner's with its invite code."),
                    p,
                );
            }
            Listing::Careers(list) => list,
        };
        let now = crate::services::game::now_secs() as u64;
        v_flex()
            .rounded(px(6.))
            .border_1()
            .border_color(p.border)
            .overflow_hidden()
            .children(
                list.iter()
                    .enumerate()
                    .map(|(i, c)| self.coop_row(c, (i == 0, elsewhere), now, p, cx)),
            )
            .into_any_element()
    }

    /// Who a saved career is with: the partner's picture and name, which open their profile, or the plain title
    /// while the list doesn't tell who the partner is. `dim` greys it for a career another room has open.
    fn coop_title(&self, career: &Career, dim: bool, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let colour = if dim { p.text_placeholder } else { p.text };
        let Some(partner) = partner(career) else {
            return div()
                .text_size(px(15.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colour)
                .truncate()
                .child(career_title(career))
                .into_any_element();
        };
        let who = Person::from(partner);
        let key = format!("coop-{}", career.career_id);
        h_flex()
            .min_w_0()
            .gap(px(6.))
            .items_center()
            .text_size(px(15.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(colour)
            .child(div().flex_shrink_0().child(tr("With")))
            .child(self.person_avatar(&key, &who, 20., p, cx))
            .child(self.person_name(&key, &who, (15., colour), p, cx))
            .into_any_element()
    }

    /// A saved career in the list. The room server says which ones the player started, and only those have a
    /// delete button; it refuses anyone else whatever the launcher offers. One that a room has open can't be
    /// continued in a second room, so its row is greyed with the room first in its line.
    fn coop_row(
        &self,
        career: &Career,
        (first, elsewhere): (bool, bool),
        now: u64,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let careers = &self.rooms.careers;
        let id = career.career_id.as_str();
        let open = !pickable(career);
        let own = career
            .room
            .as_deref()
            .is_some_and(|code| self.rooms.is_own_room(code));
        let busy = self.rooms.occupied() || careers.offer() != Offer::Ready;
        let starting = (self.rooms.starting.is_some() && careers.pick == Pick::Saved(id.to_owned()))
            || careers.preparing.as_deref() == Some(id);
        let focused = careers.focus.as_deref() == Some(id);
        // Only the player who started a career records its addons, and not while a room plays it.
        let addons = career.owned.then(|| {
            let ask = id.to_owned();
            Button::new(SharedString::from(format!("coop-addons-{id}")))
                .ghost()
                .tap_sm()
                .icon(IconName::Puzzle)
                .tooltip(tr("Update addons"))
                .disabled(open || busy || elsewhere)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.career_addons_open(ask.clone(), cx);
                }))
        });
        let edit = career.owned.then(|| {
            let ask = id.to_owned();
            Button::new(SharedString::from(format!("coop-edit-{id}")))
                .ghost()
                .tap_sm()
                .icon(IconName::SquarePen)
                .tooltip(tr("Change the calendar and the drivers' seats"))
                .on_click(cx.listener(move |this, _, _, cx| this.career_edit_open(ask.clone(), cx)))
        });
        let delete = career.owned.then(|| {
            let ask = id.to_owned();
            Button::new(SharedString::from(format!("coop-delete-{id}")))
                .ghost()
                .tap_sm()
                .icon(IconName::Trash)
                .tooltip(tr("Delete this career"))
                .loading(careers.deleting.as_deref() == Some(id))
                .disabled(careers.deleting.is_some() || own)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.room_delete_career(ask.clone(), window, cx);
                }))
        });
        let play = if own {
            Button::new(SharedString::from(format!("coop-open-{id}")))
                .primary()
                .h(px(32.))
                .px(px(18.))
                .label(tr("Open room"))
                .on_click(cx.listener(|this, _, _, cx| this.room_step_in(cx)))
        } else {
            let pick = Pick::Saved(id.to_owned());
            Button::new(SharedString::from(format!("coop-continue-{id}")))
                .when(focused, |b| b.primary())
                .when(!focused, |b| b.outline())
                .h(px(32.))
                .px(px(18.))
                .label(tr("Continue"))
                .loading(starting)
                .disabled(open || busy || elsewhere || careers.preparing.is_some())
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.coop_start(pick.clone(), window, cx);
                }))
        };
        let icon = if open && !own {
            IconName::Lock
        } else {
            IconName::Trophy
        };
        h_flex()
            .px(px(16.))
            .py(px(12.))
            .gap(px(14.))
            .items_center()
            .when(!first, |d| d.border_t_1().border_color(p.border_variant))
            .when(focused, |d| d.bg(p.accent.opacity(0.12)))
            .child(badge(icon, 36., p))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(self.coop_title(career, open && !own, p, cx))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(p.text_muted)
                            .truncate()
                            .child(career_meta(career, now)),
                    ),
            )
            .children(addons)
            .children(edit)
            .children(delete)
            .child(play)
            .into_any_element()
    }
}
