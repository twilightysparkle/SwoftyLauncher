//! The launcher's dropdown: a menu at least as wide as the control that opens it, with roomy rows, each choice's
//! count, an accent tick or checkbox on what is picked, and a panel that drops into place. A menu of one choice
//! closes on a pick; a menu of many stays open so several can be turned on, and offers Clear while any is.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::popover::{Popover, PopoverState};
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_i18n::tr;

use crate::ui::motion::{self, Enter, Motion};
use crate::ui::scale::{font_px, px};
use crate::ui::theme::{Palette, ScrollArea};

/// The narrowest a menu gets, for a short control such as Type.
const MIN_W: f32 = 232.;
const ROW_H: f32 = 38.;
/// The tallest a menu gets before its choices scroll.
const MAX_H: f32 = 460.;
/// Rows past this many arrive with the last of them, so a long menu doesn't trickle in.
const STAGGERED: usize = 5;

type Pick = Rc<dyn Fn(&mut Window, &mut App)>;

/// How many of a menu's choices can be on at once.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Mode {
    One,
    Many,
}

/// One thing a menu offers: its words, how many items it would show, whether it is on, and what picking it does.
pub(crate) struct Choice {
    label: SharedString,
    count: Option<usize>,
    on: bool,
    pick: Pick,
}

impl Choice {
    pub(crate) fn new(
        label: impl Into<SharedString>,
        on: bool,
        pick: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            label: label.into(),
            count: None,
            on,
            pick: Rc::new(pick),
        }
    }

    pub(crate) fn count(mut self, count: usize) -> Self {
        self.count = Some(count);
        self
    }
}

enum Entry {
    Choice(Choice),
    Line,
}

#[derive(IntoElement)]
pub(crate) struct Dropdown {
    id: SharedString,
    trigger: Button,
    mode: Mode,
    accent: Hsla,
    p: Palette,
    title: Option<SharedString>,
    entries: Vec<Entry>,
    clear: Option<Pick>,
}

impl Dropdown {
    pub(crate) fn new(
        id: impl Into<SharedString>,
        trigger: Button,
        mode: Mode,
        accent: Hsla,
        p: Palette,
    ) -> Self {
        Self {
            id: id.into(),
            trigger,
            mode,
            accent,
            p,
            title: None,
            entries: Vec::new(),
            clear: None,
        }
    }

    /// A quiet heading over the choices.
    pub(crate) fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub(crate) fn choice(mut self, choice: Choice) -> Self {
        self.entries.push(Entry::Choice(choice));
        self
    }

    pub(crate) fn line(mut self) -> Self {
        self.entries.push(Entry::Line);
        self
    }

    /// What Clear does; it shows under the choices while any of them is on.
    pub(crate) fn clear(mut self, clear: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.clear = Some(Rc::new(clear));
        self
    }
}

impl RenderOnce for Dropdown {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            id,
            trigger,
            mode,
            accent,
            p,
            title,
            entries,
            clear,
        } = self;
        let measured = window
            .use_keyed_state(ElementId::Name(format!("{id}-width").into()), cx, |_, _| {
                Rc::new(Cell::new(px(0.)))
            })
            .read(cx)
            .clone();
        let width = measured.get().max(px(MIN_W));
        let any_on = entries.iter().any(|e| matches!(e, Entry::Choice(c) if c.on));
        let clear = clear.filter(|_| any_on);
        let entries = Rc::new(entries);
        let menu_id = id.clone();
        let popover = Popover::new(ElementId::Name(id.clone()))
            .trigger(trigger)
            .p(px(0.))
            .bg(transparent_black())
            .shadow(Vec::new())
            .content(move |_, _, cx| {
                surface(
                    &menu_id,
                    width,
                    title.clone(),
                    &entries,
                    clear.clone(),
                    mode,
                    accent,
                    p,
                    cx,
                )
            });
        div()
            .relative()
            .flex_shrink_0()
            .child(
                canvas(
                    move |bounds, _, _| measured.set(bounds.size.width),
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .child(popover)
    }
}

#[allow(clippy::too_many_arguments)]
fn surface(
    id: &SharedString,
    width: Pixels,
    title: Option<SharedString>,
    entries: &[Entry],
    clear: Option<Pick>,
    mode: Mode,
    accent: Hsla,
    p: Palette,
    cx: &mut Context<PopoverState>,
) -> AnyElement {
    let rows = entries.iter().enumerate().map(|(i, e)| match e {
        Entry::Line => div()
            .h(px(1.))
            .mx(px(8.))
            .my(px(6.))
            .bg(p.border)
            .into_any_element(),
        Entry::Choice(c) => choice_row(id, i, c, mode, accent, p, cx),
    });
    v_flex()
        .min_w(width)
        .max_w(px(420.))
        .p(px(6.))
        .rounded(px(12.))
        .border_1()
        .border_color(p.border)
        .bg(p.popover)
        .shadow(crate::shell::topbar::panel_shadow())
        .when_some(title, |d, t| {
            d.child(
                div()
                    .px(px(10.))
                    .pt(px(6.))
                    .pb(px(6.))
                    .text_size(font_px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.text_placeholder)
                    .child(t),
            )
        })
        .child(
            v_flex()
                .id(ElementId::Name(format!("{id}-rows").into()))
                .gap(px(2.))
                .max_h(px(MAX_H))
                .children(rows)
                .scroll_y(ElementId::Name(format!("{id}-scroll").into())),
        )
        .when_some(clear, |d, clear| {
            d.child(div().h(px(1.)).mx(px(8.)).my(px(6.)).bg(p.border))
                .child(clear_row(id, clear, p, cx))
        })
        .enter(ElementId::Name(format!("{id}-panel").into()), Enter::Drop(6.))
}

fn choice_row(
    id: &SharedString,
    i: usize,
    c: &Choice,
    mode: Mode,
    accent: Hsla,
    p: Palette,
    cx: &mut Context<PopoverState>,
) -> AnyElement {
    let pick = c.pick.clone();
    let on = c.on;
    let lit = on && mode == Mode::One;
    h_flex()
        .id(ElementId::NamedInteger(id.clone(), i as u64))
        .h(px(ROW_H))
        .px(px(10.))
        .gap(px(12.))
        .items_center()
        .rounded(px(8.))
        .cursor_pointer()
        .text_size(font_px(14.))
        .text_color(if on { p.text } else { p.text_muted })
        .when(on, |d| d.font_weight(FontWeight::MEDIUM))
        .map(|d| {
            if lit {
                d.bg(accent.opacity(0.16))
                    .hover(move |s| s.bg(accent.opacity(0.22)))
            } else {
                d.hover(move |s| s.bg(p.hover).text_color(p.text))
            }
        })
        .when(mode == Mode::Many, |d| d.child(checkbox(id, i, on, accent, p)))
        .child(div().flex_1().min_w_0().truncate().child(c.label.clone()))
        .when_some(c.count, |d, n| {
            d.child(
                div()
                    .flex_shrink_0()
                    .text_size(font_px(12.5))
                    .font_weight(FontWeight::NORMAL)
                    .text_color(if on { accent } else { p.text_placeholder })
                    .child(n.to_string()),
            )
        })
        .when(mode == Mode::One, |d| {
            d.child(div().flex_shrink_0().w(px(16.)).when(on, |d| {
                d.child(Icon::new(IconName::Check).size(px(16.)).text_color(accent))
            }))
        })
        .on_click(cx.listener(move |state, _, window, cx| {
            pick(window, cx);
            if mode == Mode::One {
                state.dismiss(window, cx);
            }
        }))
        .enter_nth(
            ElementId::NamedInteger(format!("{id}-in").into(), i as u64),
            i.min(STAGGERED),
            Enter::Drop(4.),
        )
}

/// A box that fills with the accent and shows a tick while its choice is on.
fn checkbox(id: &SharedString, i: usize, on: bool, accent: Hsla, p: Palette) -> Div {
    let fill = div()
        .absolute()
        .inset_0()
        .rounded(px(4.))
        .bg(accent)
        .flex()
        .items_center()
        .justify_center()
        .child(Icon::new(IconName::Check).size(px(12.)).text_color(p.on_accent))
        .spring_to(
            ElementId::NamedInteger(format!("{id}-tick").into(), i as u64),
            if on { 1. } else { 0. },
            None,
            motion::snappy(),
            |d, v| d.opacity(v.clamp(0., 1.)),
        );
    div()
        .relative()
        .flex_shrink_0()
        .size(px(18.))
        .rounded(px(5.))
        .border_2()
        .border_color(if on { accent } else { p.text_placeholder })
        .child(fill)
}

fn clear_row(id: &SharedString, clear: Pick, p: Palette, cx: &mut Context<PopoverState>) -> AnyElement {
    h_flex()
        .id(ElementId::Name(format!("{id}-clear").into()))
        .h(px(ROW_H))
        .px(px(10.))
        .gap(px(12.))
        .items_center()
        .rounded(px(8.))
        .cursor_pointer()
        .text_size(font_px(14.))
        .text_color(p.text_muted)
        .hover(move |s| s.bg(p.hover).text_color(p.text))
        .child(Icon::new(IconName::X).size(px(16.)))
        .child(tr("Clear"))
        .on_click(cx.listener(move |state, _, window, cx| {
            clear(window, cx);
            state.dismiss(window, cx);
        }))
        .into_any_element()
}
