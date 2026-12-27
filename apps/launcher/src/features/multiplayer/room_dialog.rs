use crate::ui::scale::{Hit, font_px, line_px, px};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::Input;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{Disableable, Icon, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::online::multiplayer::types::RoomSummary;
use swofty_core::profile::VANILLA;
use swofty_i18n::{tr, trf, trn};

use super::career::career_code_hint;
use super::model::*;
use super::state::*;
use crate::shell::{Page, Shell};
use crate::ui::format::size;
use crate::ui::theme::Palette;
use crate::ui::tokens::Tone;
use crate::ui::{Callout, Field, Overlay, Pill, badge, label, monogram, side_scroll_on};

impl Shell {
    /// The popup over a rooms page's list: creating a room, joining one by its invite code, or joining an open
    /// room on the Multiplayer page, and joining by code on the Co-op page.
    pub(crate) fn multiplayer_dialog(
        &mut self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        let page = self.navigation.page;
        let rooms = matches!(page, Page::Multiplayer | Page::Coop);
        if !rooms || self.room_on(page) || !self.rooms.form_on(page) {
            return None;
        }
        let card = match self.rooms.dialog.clone()? {
            RoomDialog::Code => self.code_dialog(page == Page::Coop, p, cx),
            RoomDialog::NewCareer if page == Page::Coop => self.new_career_dialog(p, cx),
            RoomDialog::CareerAddons if page == Page::Coop => self.set_change_dialog(p, cx),
            RoomDialog::CareerEdits if page == Page::Coop => self.career_edits_dialog(p, cx)?,
            // The Co-op page has no other popup, and the Multiplayer page none of the Co-op page's.
            RoomDialog::NewCareer | RoomDialog::CareerAddons | RoomDialog::CareerEdits => return None,
            _ if page == Page::Coop => return None,
            RoomDialog::Create => self.create_dialog(p, cx),
            RoomDialog::Join(code) => match self.rooms.lobby.rooms.iter().find(|r| r.code == code).cloned() {
                Some(room) => self.join_dialog(&room, p, cx),
                None => self.closed_dialog(p, cx),
            },
        };
        let shell = cx.entity().downgrade();
        Some(
            Overlay::new("mp-dialog")
                .below_title_bar()
                .scrolls()
                .on_dismiss(move |_, cx| {
                    shell.update(cx, |s, cx| s.room_close_dialog(cx)).ok();
                })
                .child(card),
        )
    }

    fn join_dialog(&self, room: &RoomSummary, p: Palette, cx: &mut Context<Self>) -> Div {
        let fit = self.rooms.fit(room);
        let tiles = self.rooms.tiles(room);
        let steps = join_steps(room, &fit, !self.game.processes.is_empty());
        let joining = self.rooms.starting.as_deref() == Some(room.code.as_str());
        let full = room.members >= room.max_members;
        let stop = match &fit {
            _ if full => Some(
                Callout::warning(tr("Every place is taken. Try again when someone leaves."))
                    .title(tr("This room is full")),
            ),
            Fit::Blocked(why) => Some(Callout::error(why.clone()).title(tr("You can't join this room yet"))),
            _ => None,
        };
        let code = room.code.clone();
        let join = Button::new("mp-join")
            .primary()
            .h(px(38.))
            .px(px(18.))
            .icon(IconName::LogIn)
            .label(self.start_label(joining, tr("Join room")))
            .loading(joining)
            .disabled(stop.is_some() || self.rooms.busy())
            .on_click(cx.listener(move |this, _, window, cx| {
                this.room_play(Start::Join(code.clone()), window, cx);
            }));
        let face = self
            .face(&room.host.name, room.host.avatar.as_deref(), 44., p)
            .into_any_element();
        dialog_card(580., p)
            .child(self.dialog_head(
                face,
                room.name.clone(),
                Some(trf!(
                    "Hosted by {host} \u{00b7} {players}",
                    host = room.host.name,
                    players = room_meta_players(room)
                )),
                p,
                cx,
            ))
            .child(
                h_flex()
                    .gap(px(6.))
                    .child(Pill::new(tr("Public room")).tone(Tone::Info))
                    .child(Pill::new(tr("Addon Browser addons only"))),
            )
            .child(
                v_flex()
                    .gap(px(10.))
                    .child(label(
                        trf!("HOST'S ADDONS \u{00b7} {count}", count = tiles.len()),
                        p,
                    ))
                    .child(self.addon_strip(
                        ("mp-dialog-addons", "mp-dialog-addons-more"),
                        &tiles,
                        &self.rooms.dialog_scroll,
                        p.surface,
                        p,
                        cx,
                    )),
            )
            .child(
                v_flex()
                    .gap(px(12.))
                    .child(label(tr("WHEN YOU JOIN"), p))
                    .children(steps.iter().enumerate().map(|(i, s)| join_step(i + 1, s, p))),
            )
            .children(stop)
            .children(self.room_software_line().map(Callout::info))
            .children(self.rooms.error.clone().map(Callout::error))
            .child(self.dialog_foot(join, cx))
    }

    fn closed_dialog(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let close = Button::new("mp-closed-ok")
            .primary()
            .h(px(38.))
            .px(px(18.))
            .label(tr("Back to rooms"))
            .on_click(cx.listener(|this, _, _, cx| this.room_close_dialog(cx)));
        dialog_card(460., p)
            .child(self.dialog_head(
                badge(IconName::Users, 44., p).into_any_element(),
                tr("This room closed").to_owned(),
                Some(tr("The host closed it, or it isn't listed any more.").to_owned()),
                p,
                cx,
            ))
            .child(h_flex().child(div().flex_1()).child(close))
    }

    /// Joining a private room by its invite code. On the Co-op page (`coop`) it is the partner's way into a
    /// career, and says what the game does there.
    fn code_dialog(&self, coop: bool, p: Palette, cx: &mut Context<Self>) -> Div {
        let typed = !self.rooms.code.read(cx).value().trim().is_empty();
        let joining = self
            .rooms
            .starting
            .as_ref()
            .is_some_and(|s| s.as_str() != "create");
        let join = Button::new("mp-join-code")
            .primary()
            .h(px(38.))
            .px(px(18.))
            .icon(IconName::LogIn)
            .label(self.start_label(joining, tr("Join room")))
            .loading(joining)
            .disabled(!typed || self.rooms.busy())
            .on_click(cx.listener(|this, _, window, cx| this.room_join_code(window, cx)));
        let about = if coop {
            tr("Your partner's room isn't listed. Ask them for its invite code.")
        } else {
            tr("Private rooms aren't listed. Ask the host for the invite code.")
        };
        let addons = if coop {
            tr(
                "The career's addons come from the Addon Browser. Any you don't have are installed automatically.",
            )
        } else {
            tr(
                "A private room can use addons that aren't on the Addon Browser. The ones in your Library turn on for the room by themselves, and if any are missing you'll see which to get from the host.",
            )
        };
        dialog_card(480., p)
            .child(self.dialog_head(
                badge(IconName::KeyRound, 44., p).into_any_element(),
                tr("Join with code").to_owned(),
                Some(about.to_owned()),
                p,
                cx,
            ))
            .child(Field::new(
                tr("Invite code"),
                Input::new(&self.rooms.code).large().disabled(self.rooms.busy()),
            ))
            .children(coop.then(|| Callout::info(career_code_hint()).icon(IconName::Trophy)))
            .child(Callout::info(addons).icon(IconName::Lock))
            .children(self.room_software_line().map(Callout::info))
            .children(self.rooms.error.clone().map(Callout::error))
            .child(self.dialog_foot(join, cx))
    }

    fn create_dialog(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let m = &self.rooms;
        let creating = m.starting.as_deref() == Some("create");
        let blocked = create_check(m.public, m.check.as_ref()) != CreateCheck::Ready;
        let create = Button::new("mp-create")
            .primary()
            .h(px(38.))
            .px(px(18.))
            .icon(IconName::Plus)
            .label(self.start_label(creating, tr("Create room")))
            .loading(creating)
            .disabled(blocked || m.busy())
            .on_click(cx.listener(|this, _, window, cx| this.room_create(window, cx)));
        let who = h_flex()
            .items_stretch()
            .gap(px(10.))
            .child(self.visibility_choice(
                true,
                IconName::Globe,
                tr("Public"),
                tr("Listed for everyone. Addon Browser addons only."),
                p,
                cx,
            ))
            .child(self.visibility_choice(
                false,
                IconName::Lock,
                tr("Private"),
                tr("Join with the invite code. Private addons allowed."),
                p,
                cx,
            ));
        dialog_card(560., p)
            .child(self.dialog_head(
                badge(IconName::Users, 44., p).into_any_element(),
                tr("Create a room").to_owned(),
                Some(tr("F1 25 opens its lobby, where you pick the tracks and settings.").to_owned()),
                p,
                cx,
            ))
            .child(Field::new(tr("Room name"), Input::new(&m.name).large()))
            .child(Field::new(tr("Who can join"), who))
            .child(Field::new(tr("Players"), self.players_menu(cx)))
            .child(self.addons_check(p, cx))
            .children((self.library.profile.name == VANILLA).then(|| Callout::info(vanilla_room_text())))
            .children(self.room_software_line().map(Callout::info))
            .children(m.error.clone().map(Callout::error))
            .child(self.dialog_foot(create, cx))
    }

    fn visibility_choice(
        &self,
        public: bool,
        icon: IconName,
        title: &'static str,
        body: &'static str,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let on = self.rooms.public == public;
        v_flex()
            .id(if public { "mp-public" } else { "mp-private" })
            .flex_1()
            .min_w_0()
            .gap(px(6.))
            .p(px(14.))
            .rounded(px(10.))
            .border_1()
            .border_color(if on { p.accent } else { p.border })
            .when(on, |d| d.bg(p.selected))
            .cursor_pointer()
            .hover(move |s| s.border_color(p.accent))
            .child(
                h_flex()
                    .gap(px(8.))
                    .items_center()
                    .child(
                        Icon::new(icon)
                            .size(px(16.))
                            .text_color(if on { p.accent } else { p.text_muted }),
                    )
                    .child(
                        div()
                            .text_size(font_px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(div().flex_1())
                    .when(on, |d| {
                        d.child(
                            Icon::new(IconName::CircleCheck)
                                .size(px(16.))
                                .text_color(p.accent),
                        )
                    }),
            )
            .child(
                div()
                    .text_size(font_px(12.))
                    .line_height(line_px(17.))
                    .text_color(p.text_muted)
                    .child(body),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.rooms.public = public;
                cx.notify();
            }))
    }

    fn players_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let shell = cx.entity().downgrade();
        let chosen = self.rooms.max;
        Button::new("mp-max")
            .outline()
            .w(px(180.))
            .label(trn(usize::from(chosen), "{count} player", "{count} players"))
            .dropdown_caret(true)
            .dropdown_menu_with_anchor(Anchor::TopLeft, move |mut menu, _, _| {
                menu = menu.max_h(px(320.)).scrollable(true).min_w(px(180.));
                for n in room_sizes() {
                    let shell = shell.clone();
                    menu = menu.item(
                        PopupMenuItem::new(trn(usize::from(n), "{count} player", "{count} players"))
                            .checked(n == chosen)
                            .on_click(move |_, _, cx| {
                                shell
                                    .update(cx, |s, cx| {
                                        s.rooms.max = n;
                                        cx.notify();
                                    })
                                    .ok();
                            }),
                    );
                }
                menu
            })
    }

    /// Whether this profile's addons can go in the room being created: a public room takes only the Addon
    /// Browser's, as installed. A private room takes any.
    fn addons_check(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let m = &self.rooms;
        let names = match create_check(m.public, m.check.as_ref()) {
            CreateCheck::Checking => {
                return h_flex()
                    .gap(px(8.))
                    .items_center()
                    .text_size(font_px(13.))
                    .text_color(p.text_muted)
                    .child(Spinner::new().with_size(px(14.)))
                    .child(tr("Checking your addons\u{2026}"))
                    .into_any_element();
            }
            CreateCheck::Barred(barred) => {
                let lines = barred_lines(barred).join("\n");
                return Callout::warning(format!(
                    "{lines}\n{}",
                    tr("Turn these off in your profile to create the room. Outside rooms they still work.")
                ))
                .title(trn(
                    barred.len(),
                    "{count} cosmetic addon in this profile can't go in a room",
                    "{count} cosmetic addons in this profile can't go in a room",
                ))
                .into_any_element();
            }
            CreateCheck::Unreachable(names) => {
                return Callout::warning(trf!(
                    "These addons can't be checked: {names}. Try again later, or turn them off in your profile.",
                    names = names.join(", ")
                ))
                .title(tr("The Addon Browser can't be reached"))
                .into_any_element();
            }
            CreateCheck::Ready if !m.public => {
                return Callout::info(tr(
                    "Only people with the invite code can join. They need any addon that isn't on the Addon Browser in their Library.",
                ))
                .icon(IconName::Lock)
                .into_any_element();
            }
            CreateCheck::Ready => {
                return h_flex()
                    .gap(px(8.))
                    .items_center()
                    .text_size(font_px(13.))
                    .text_color(p.text_muted)
                    .child(
                        Icon::new(IconName::CircleCheck)
                            .size(px(15.))
                            .flex_shrink_0()
                            .text_color(p.success),
                    )
                    .child(div().flex_1().min_w_0().child(tr(
                        "Every addon in this profile is on the Addon Browser, so anyone can join.",
                    )))
                    .into_any_element();
            }
            CreateCheck::Unlisted(names) => names,
        };
        v_flex()
            .gap(px(10.))
            .p(px(14.))
            .rounded(px(8.))
            .bg(p.warning.opacity(0.08))
            .border_1()
            .border_color(p.warning.opacity(0.4))
            .child(
                h_flex()
                    .gap(px(8.))
                    .items_center()
                    .child(
                        Icon::new(IconName::TriangleAlert)
                            .size(px(15.))
                            .flex_shrink_0()
                            .text_color(p.warning),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(font_px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(trn(
                                names.len(),
                                "{count} addon in this profile isn't on the Addon Browser",
                                "{count} addons in this profile aren't on the Addon Browser",
                            )),
                    ),
            )
            .child(
                h_flex()
                    .flex_wrap()
                    .gap(px(6.))
                    .children(names.iter().map(|n| Pill::new(n.clone()))),
            )
            .child(div().text_size(font_px(12.)).line_height(line_px(17.)).text_color(p.text_muted).child(tr(
                "A public room only uses Addon Browser addons, so anyone can download them. Make the room private, or turn these off in your profile.",
            )))
            .child(
                h_flex().child(
                    Button::new("mp-make-private")
                        .outline()
                        .tap_sm()
                        .icon(IconName::Lock)
                        .label(tr("Make it private"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.rooms.public = false;
                            cx.notify();
                        })),
                ),
            )
            .into_any_element()
    }

    /// The host's addons in a row that scrolls sideways, on a panel filled with `solid`.
    pub(super) fn addon_strip(
        &self,
        ids: (&'static str, &'static str),
        tiles: &[Tile],
        handle: &ScrollHandle,
        solid: Hsla,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if tiles.is_empty() {
            return div()
                .text_size(font_px(13.))
                .text_color(p.text_muted)
                .child(tr("No addons: the host plays plain F1 25."))
                .into_any_element();
        }
        let row = h_flex()
            .id(ids.0)
            .w_full()
            .gap(px(8.))
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .children(tiles.iter().map(|t| addon_tile(t, p)));
        side_scroll_on(ids.1, row, handle, solid, p, cx).into_any_element()
    }

    pub(super) fn dialog_head(
        &self,
        icon: AnyElement,
        title: String,
        subtitle: Option<String>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        h_flex()
            .gap(px(14.))
            .items_center()
            .child(icon)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(font_px(18.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(title),
                    )
                    .children(
                        subtitle.map(|s| div().text_size(font_px(13.)).text_color(p.text_muted).child(s)),
                    ),
            )
            .child(dialog_close(cx))
    }

    /// The label of a popup's button that opens a room: `idle`, or how far the read it waits for is while it is
    /// `starting` one.
    pub(super) fn start_label(&self, starting: bool, idle: &'static str) -> SharedString {
        match self.rooms.read_shown.filter(|_| starting) {
            Some(r) => trf!(
                "Checking addons: {read} of {whole}",
                read = size(r.bytes),
                whole = size(r.total_bytes)
            )
            .into(),
            None => idle.into(),
        }
    }

    pub(super) fn dialog_foot(&self, primary: Button, cx: &mut Context<Self>) -> Div {
        h_flex()
            .gap(px(8.))
            .pt(px(4.))
            .child(div().flex_1())
            .child(
                Button::new("mp-dialog-cancel")
                    .ghost()
                    .h(px(38.))
                    .px(px(14.))
                    .label(tr("Cancel"))
                    .on_click(cx.listener(|this, _, _, cx| this.room_close_dialog(cx))),
            )
            .child(primary)
    }
}

pub(super) fn dialog_close(cx: &mut Context<Shell>) -> Button {
    Button::new("mp-dialog-close")
        .ghost()
        .tap_sm()
        .icon(IconName::X)
        .on_click(cx.listener(|this, _, _, cx| this.room_close_dialog(cx)))
}

pub(super) fn dialog_card(width: f32, p: Palette) -> Div {
    v_flex()
        .w(px(width))
        .max_w_full()
        .gap(px(18.))
        .p(px(24.))
        .rounded(px(12.))
        .bg(p.surface)
        .border_1()
        .border_color(p.border_variant)
        .shadow_lg()
        .text_color(p.text)
}

pub(super) fn join_step(n: usize, step: &JoinStep, p: Palette) -> Div {
    h_flex()
        .gap(px(12.))
        .items_start()
        .child(
            div()
                .size(px(24.))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(p.selected)
                .text_size(font_px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.accent)
                .child(n.to_string()),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(font_px(14.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(step.title.clone()),
                )
                .child(
                    div()
                        .text_size(font_px(13.))
                        .line_height(line_px(18.))
                        .text_color(p.text_muted)
                        .child(step.detail.clone()),
                ),
        )
}

fn addon_tile(t: &Tile, p: Palette) -> Div {
    let (icon, tone, word) = match t.mark {
        Some(Mark::Have) => (Some(IconName::Check), p.success, Some(tr("In your Library"))),
        Some(Mark::Installs) => (Some(IconName::Download), p.accent, Some(tr("Downloads"))),
        Some(Mark::Lacks) => (Some(IconName::X), p.error, Some(tr("Not on the Addon Browser"))),
        None => (None, p.text_muted, None),
    };
    h_flex()
        .w(px(220.))
        .flex_shrink_0()
        .gap(px(10.))
        .p(px(10.))
        .rounded(px(8.))
        .border_1()
        .border_color(p.border)
        .bg(p.elevated)
        .child(monogram(&t.name, 34., p))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(font_px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .truncate()
                        .child(t.name.clone()),
                )
                .child(
                    h_flex()
                        .gap(px(5.))
                        .items_center()
                        .text_size(font_px(12.))
                        .children(
                            t.version
                                .clone()
                                .map(|v| div().flex_shrink_0().text_color(p.text_muted).child(v)),
                        )
                        .children(icon.map(|i| Icon::new(i).size(px(12.)).text_color(tone)))
                        .children(word.map(|w| div().min_w_0().truncate().text_color(tone).child(w))),
                ),
        )
}
