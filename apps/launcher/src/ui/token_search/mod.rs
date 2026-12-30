//! A search field whose `key:value` qualifiers show as chips inside it, with a dropdown that suggests keys and values
//! as they are typed. The page using it says what the qualifiers mean: it hands over the chips and the suggestions
//! each frame and hears back what was picked.

mod query;
#[cfg(test)]
mod tests;

pub(crate) use query::{Key, Parsed, Token, Typing, format, known, matches, parse, rank, replaced, typing};

use std::ops::Range;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{
    Backspace, Enter, Escape, IndentInline, Input, InputEvent, InputState, MoveDown, MoveUp,
};
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_i18n::tr;

use crate::ui::label;
use crate::ui::motion::{Enter as Arrive, Motion};
use crate::ui::scale::{font_px, px};
use crate::ui::theme::Palette;

pub(crate) const FIELD_H: f32 = 54.;
const RADIUS: f32 = 12.;
const ROW_H: f32 = 34.;
const MENU_GAP: f32 = 6.;
const MENU_MAX_H: f32 = 420.;
const MENU_MIN_W: f32 = 440.;
const RECENT_KEPT: usize = 5;

/// A token search's text field, what its dropdown is doing and the searches made in it.
pub(crate) struct TokenSearch {
    pub(crate) input: Entity<InputState>,
    placeholder: &'static str,
    focused: bool,
    closed: bool,
    highlight: Option<usize>,
    recent: Vec<String>,
    order: Vec<Token>,
    _events: Subscription,
}

impl TokenSearch {
    /// A token search showing `placeholder` while it has no chips and no text, kept at `get` in its view.
    pub(crate) fn new<T: 'static>(
        placeholder: &'static str,
        get: fn(&mut T) -> &mut TokenSearch,
        window: &mut Window,
        cx: &mut Context<T>,
    ) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx));
        let events = cx.subscribe(&input, move |this: &mut T, _, e: &InputEvent, cx| {
            let s = get(this);
            match e {
                InputEvent::Change => {
                    s.closed = false;
                    s.highlight = None;
                }
                InputEvent::Focus => {
                    s.focused = true;
                    s.closed = false;
                }
                InputEvent::Blur => s.focused = false,
                InputEvent::PressEnter { .. } => return,
            }
            cx.notify();
        });
        Self {
            input,
            placeholder,
            focused: false,
            closed: false,
            highlight: None,
            recent: Vec::new(),
            order: Vec::new(),
            _events: events,
        }
    }

    /// The free text typed.
    pub(crate) fn text(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }

    /// What is typed at the cursor, and the bytes it covers.
    pub(crate) fn typing(&self, keys: &[Key], cx: &App) -> (Range<usize>, Typing) {
        let input = self.input.read(cx);
        typing(&input.value(), input.cursor(), keys)
    }

    /// Whether the field has the keyboard.
    pub(crate) fn focused(&self) -> bool {
        self.focused
    }

    /// Whether the dropdown shows, given something to suggest.
    pub(crate) fn open(&self) -> bool {
        self.focused && !self.closed
    }

    pub(crate) fn close(&mut self) {
        self.closed = true;
        self.highlight = None;
    }

    /// Puts the cursor in the field.
    pub(crate) fn focus(&self, window: &mut Window, cx: &mut App) {
        self.input.update(cx, |s, cx| s.focus(window, cx));
    }

    /// Sets the free text, which doesn't count as typing it.
    pub(crate) fn set_text(&mut self, text: String, window: &mut Window, cx: &mut App) {
        self.highlight = None;
        self.input.update(cx, |s, cx| s.set_value(text, window, cx));
    }

    /// The free text with `range` replaced by `with`.
    pub(crate) fn replace(&mut self, range: Range<usize>, with: &str, window: &mut Window, cx: &mut App) {
        let text = replaced(&self.text(cx), range, with);
        self.set_text(text, window, cx);
    }

    /// Remembers a search made, newest first.
    pub(crate) fn remember(&mut self, search: String) {
        if search.trim().is_empty() {
            return;
        }
        self.recent.retain(|s| *s != search);
        self.recent.insert(0, search);
        self.recent.truncate(RECENT_KEPT);
    }

    /// The searches made, newest first.
    pub(crate) fn recent(&self) -> &[String] {
        &self.recent
    }

    /// `tokens` in the order their chips first showed, a new one last.
    pub(crate) fn arrange(&mut self, tokens: Vec<Token>) -> Vec<Token> {
        self.order.retain(|t| tokens.contains(t));
        for t in tokens {
            if !self.order.contains(&t) {
                self.order.push(t);
            }
        }
        self.order.clone()
    }
}

/// A qualifier the search holds, drawn as a chip in the field.
pub(crate) struct ChipView {
    pub(crate) key: SharedString,
    pub(crate) value: SharedString,
    pub(crate) tint: Hsla,
    pub(crate) icon: Option<AnyElement>,
}

/// A titled group of rows in the dropdown.
pub(crate) struct Section {
    pub(crate) title: SharedString,
    pub(crate) rows: Vec<Suggestion>,
}

/// A row of the dropdown: an icon, a label with the typed part marked, a hint and a count.
pub(crate) struct Suggestion {
    pub(crate) icon: Option<AnyElement>,
    pub(crate) label: SharedString,
    pub(crate) mark: Range<usize>,
    pub(crate) hint: Option<SharedString>,
    pub(crate) count: Option<usize>,
}

/// What was done in a token search, for its page to act on.
pub(crate) enum Act {
    /// The dropdown's row at this index, counting through every section, was picked.
    Pick(usize),
    /// The chip at this index was removed.
    Remove(usize),
    /// Enter with no row picked: the search as it stands.
    Submit,
    /// The clear button: every chip and the text go.
    Clear,
}

/// What a page does when something is done in its token search.
pub(crate) type OnAct<T> = Rc<dyn Fn(&mut T, Act, &mut Window, &mut Context<T>)>;

/// A token search drawn for one frame.
pub(crate) struct TokenField<T: 'static> {
    pub(crate) id: &'static str,
    pub(crate) chips: Vec<ChipView>,
    pub(crate) menu: Vec<Section>,
    /// Whether Enter picks the first row when none is highlighted.
    pub(crate) pick_first: bool,
    pub(crate) get: fn(&mut T) -> &mut TokenSearch,
    pub(crate) on: OnAct<T>,
    /// How tall the field is, [`FIELD_H`] on a page and less in a bar.
    pub(crate) height: f32,
    /// Shown instead of the search's own placeholder.
    pub(crate) placeholder: Option<&'static str>,
}

fn kbd(text: &'static str, p: Palette) -> Div {
    div()
        .h(px(18.))
        .px(px(5.))
        .flex()
        .items_center()
        .rounded(px(4.))
        .border_1()
        .border_color(p.border)
        .bg(p.background)
        .text_size(font_px(10.5))
        .text_color(p.text_muted)
        .child(text)
}

impl<T: 'static> TokenField<T> {
    pub(crate) fn render(mut self, search: &TokenSearch, p: Palette, cx: &mut Context<T>) -> Stateful<Div> {
        let rows: usize = self.menu.iter().map(|s| s.rows.len()).sum();
        let open = search.open() && rows > 0;
        let lit = search
            .highlight
            .or(self.pick_first.then_some(0))
            .filter(|&i| open && i < rows);
        let chips = self.chips.len();
        let empty = chips == 0 && search.input.read(cx).value().is_empty();
        let (get, on) = (self.get, self.on.clone());
        let on_down = cx.listener(move |this: &mut T, _: &MoveDown, _, cx| {
            if open {
                get(this).highlight = Some(lit.map_or(0, |i| (i + 1) % rows));
                cx.stop_propagation();
                cx.notify();
            }
        });
        let on_up = cx.listener(move |this: &mut T, _: &MoveUp, _, cx| {
            if open {
                get(this).highlight = Some(lit.map_or(rows - 1, |i| (i + rows - 1) % rows));
                cx.stop_propagation();
                cx.notify();
            }
        });
        let on_escape = cx.listener(move |this: &mut T, _: &Escape, _, cx| {
            if open {
                get(this).close();
                cx.stop_propagation();
                cx.notify();
            }
        });
        let on_tab = cx.listener({
            let on = on.clone();
            move |this: &mut T, _: &IndentInline, window, cx| {
                if open {
                    cx.stop_propagation();
                    on(this, Act::Pick(lit.unwrap_or(0)), window, cx);
                }
            }
        });
        let on_enter = cx.listener({
            let on = on.clone();
            move |this: &mut T, _: &Enter, window, cx| {
                cx.stop_propagation();
                on(this, lit.map_or(Act::Submit, Act::Pick), window, cx);
            }
        });
        let on_backspace = cx.listener(move |this: &mut T, _: &Backspace, window, cx| {
            let input = get(this).input.read(cx);
            if chips > 0 && input.cursor() == 0 && input.selected_range().is_empty() {
                cx.stop_propagation();
                on(this, Act::Remove(chips - 1), window, cx);
            }
        });
        let focused = search.focused;
        let chip_views: Vec<AnyElement> = std::mem::take(&mut self.chips)
            .into_iter()
            .enumerate()
            .map(|(i, c)| self.chip_view(i, c, p, cx))
            .collect();
        let input = search.input.clone();
        let trailing = if empty {
            (!focused)
                .then(|| h_flex().gap(px(3.)).child(kbd("Ctrl", p)).child(kbd("K", p)))
                .map(IntoElement::into_any_element)
        } else {
            let on = self.on.clone();
            Some(
                div()
                    .id(SharedString::from(format!("{}-clear", self.id)))
                    .size(px(24.))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .text_color(p.text_placeholder)
                    .hover(move |s| s.bg(p.hover).text_color(p.text))
                    .child(Icon::new(IconName::X).size(px(14.)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            on(this, Act::Clear, window, cx);
                        }),
                    )
                    .into_any_element(),
            )
        };
        let field = h_flex()
            .id(SharedString::from(format!("{}-field", self.id)))
            .h(px(self.height))
            .w_full()
            .pl(px(18.))
            .pr(px(10.))
            .gap(px(10.))
            .rounded(px(RADIUS))
            .border_1()
            .bg(p.surface)
            .overflow_hidden()
            .cursor_text()
            .map(|d| {
                if focused {
                    d.border_color(p.accent).shadow(vec![BoxShadow {
                        color: p.accent.opacity(0.22),
                        offset: point(px(0.), px(0.)),
                        blur_radius: px(0.),
                        spread_radius: px(3.),
                        inset: false,
                    }])
                } else {
                    d.border_color(p.border)
                        .hover(move |s| s.border_color(p.text_placeholder))
                }
            })
            .on_mouse_down(MouseButton::Left, {
                let input = input.clone();
                move |_, window, cx| input.update(cx, |s, cx| s.focus(window, cx))
            })
            .child(Icon::new(IconName::Search).size(px(20.)).text_color(if focused {
                p.accent
            } else {
                p.text_placeholder
            }))
            .child(
                h_flex()
                    .min_w_0()
                    .overflow_hidden()
                    .gap(px(10.))
                    .children(chip_views),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(80.))
                    .relative()
                    .child(
                        Input::new(&input)
                            .appearance(false)
                            .px(px(0.))
                            .text_size(font_px(16.)),
                    )
                    .when(empty, |d| {
                        d.child(
                            div()
                                .absolute()
                                .inset_0()
                                .flex()
                                .items_center()
                                .text_size(font_px(16.))
                                .text_color(p.text_placeholder)
                                .truncate()
                                .child(self.placeholder.unwrap_or(search.placeholder)),
                        )
                    }),
            )
            .children(trailing);
        let id = self.id;
        let menu = open.then(|| self.menu_view(rows, lit, p, cx));
        div()
            .id(id)
            .relative()
            .w_full()
            .capture_action(on_down)
            .capture_action(on_up)
            .capture_action(on_escape)
            .capture_action(on_tab)
            .capture_action(on_enter)
            .capture_action(on_backspace)
            .on_mouse_down_out(cx.listener(move |this: &mut T, _, _, cx| {
                let s = get(this);
                if s.open() {
                    s.close();
                    cx.notify();
                }
            }))
            .child(field)
            .children(menu)
    }

    fn chip_view(&self, i: usize, c: ChipView, p: Palette, cx: &mut Context<T>) -> AnyElement {
        let on = self.on.clone();
        let tint = c.tint;
        let entered = format!("{}-chip-enter-{}:{}", self.id, c.key, c.value);
        h_flex()
            .id(SharedString::from(format!("{}-chip-{i}", self.id)))
            .h(px(30.))
            .pl(px(8.))
            .pr(px(4.))
            .gap(px(6.))
            .flex_shrink_0()
            .items_center()
            .rounded(px(7.))
            .border_1()
            .border_color(tint.opacity(0.45))
            .bg(tint.opacity(0.14))
            .text_size(font_px(13.))
            .cursor_default()
            .children(c.icon)
            .child(div().text_color(tint).child(format!("{}:", c.key)))
            .child(
                div()
                    .max_w(px(170.))
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(p.text)
                    .child(c.value),
            )
            .child(
                div()
                    .id(SharedString::from(format!("{}-chip-x-{i}", self.id)))
                    .size(px(18.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.))
                    .cursor_pointer()
                    .text_color(p.text_muted)
                    .hover(move |s| s.bg(tint.opacity(0.28)).text_color(p.text))
                    .child(Icon::new(IconName::X).size(px(12.)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            on(this, Act::Remove(i), window, cx);
                        }),
                    ),
            )
            .enter(entered, Arrive::Fade)
    }

    fn menu_view(mut self, rows: usize, lit: Option<usize>, p: Palette, cx: &mut Context<T>) -> Deferred {
        let sections = std::mem::take(&mut self.menu);
        let mut items: Vec<AnyElement> = Vec::with_capacity(rows + sections.len());
        let mut at = 0;
        for (n, section) in sections.into_iter().enumerate() {
            items.push(
                div()
                    .px(px(14.))
                    .pt(px(if n == 0 { 8. } else { 12. }))
                    .pb(px(4.))
                    .child(label(section.title.to_uppercase(), p))
                    .into_any_element(),
            );
            for row in section.rows {
                items.push(self.suggestion_row(at, row, lit == Some(at), p, cx));
                at += 1;
            }
        }
        let hint =
            |keys: &'static str, what: &'static str| h_flex().gap(px(5.)).child(kbd(keys, p)).child(what);
        let entered = format!("{}-menu-enter", self.id);
        deferred(
            div()
                .absolute()
                .top(px(self.height + MENU_GAP))
                .left_0()
                .w_full()
                .min_w(px(MENU_MIN_W))
                .child(
                    v_flex()
                        .id(SharedString::from(format!("{}-menu", self.id)))
                        .occlude()
                        .w_full()
                        .max_h(px(MENU_MAX_H))
                        .rounded(px(RADIUS))
                        .border_1()
                        .border_color(p.border)
                        .bg(p.elevated)
                        .shadow_lg()
                        .overflow_hidden()
                        .child(
                            v_flex()
                                .id(SharedString::from(format!("{}-menu-rows", self.id)))
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .pb(px(6.))
                                .children(items),
                        )
                        .child(
                            h_flex()
                                .h(px(32.))
                                .px(px(14.))
                                .gap(px(16.))
                                .flex_shrink_0()
                                .border_t_1()
                                .border_color(p.border_variant)
                                .text_size(font_px(11.))
                                .text_color(p.text_placeholder)
                                .child(hint("↑ ↓", tr("to move")))
                                .child(hint("Enter", tr("to pick")))
                                .child(hint("Esc", tr("to close"))),
                        )
                        .enter(entered, Arrive::Drop(6.)),
                ),
        )
        .with_priority(1)
    }

    fn suggestion_row(
        &self,
        i: usize,
        row: Suggestion,
        lit: bool,
        p: Palette,
        cx: &mut Context<T>,
    ) -> AnyElement {
        let (id, get, on) = (self.id, self.get, self.on.clone());
        let marked = (!row.mark.is_empty() && row.label.get(row.mark.clone()).is_some()).then(|| {
            (
                row.mark.clone(),
                HighlightStyle {
                    color: Some(p.accent_hover),
                    font_weight: Some(FontWeight::SEMIBOLD),
                    ..HighlightStyle::default()
                },
            )
        });
        h_flex()
            .id(SharedString::from(format!("{id}-row-{i}")))
            .h(px(ROW_H))
            .mx(px(6.))
            .px(px(8.))
            .gap(px(10.))
            .flex_shrink_0()
            .items_center()
            .rounded(px(6.))
            .cursor_pointer()
            .when(lit, |d| d.bg(p.selected))
            .on_mouse_move(cx.listener(move |this: &mut T, _, _, cx| {
                let s = get(this);
                if s.highlight != Some(i) {
                    s.highlight = Some(i);
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    on(this, Act::Pick(i), window, cx);
                }),
            )
            .child(
                div()
                    .size(px(22.))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .children(row.icon),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(font_px(13.))
                    .text_color(p.text)
                    .child(StyledText::new(row.label).with_highlights(marked)),
            )
            .children(row.hint.map(|hint| {
                div()
                    .flex_shrink_0()
                    .max_w(px(260.))
                    .truncate()
                    .text_size(font_px(12.))
                    .text_color(p.text_placeholder)
                    .child(hint)
            }))
            .children(row.count.map(|n| {
                div()
                    .flex_shrink_0()
                    .min_w(px(24.))
                    .text_right()
                    .text_size(font_px(12.))
                    .text_color(p.text_muted)
                    .child(n.to_string())
            }))
            .when(lit, |d| {
                d.child(
                    Icon::new(IconName::CornerDownLeft)
                        .size(px(13.))
                        .text_color(p.text_muted),
                )
            })
            .into_any_element()
    }
}
