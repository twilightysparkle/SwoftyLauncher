//! Several publishers on one line: their pictures overlapping, the first in front, then "by A, B and C".

use gpui_kit::component::h_flex;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::catalog::Publisher;
use swofty_i18n::{tr, trn};

use super::View;
use crate::shell::Shell;
use crate::ui::scale::{font_px, px};
use crate::ui::theme::Palette;

/// A name longer than this may be cut short when the line runs out of room.
const KEPT_WHOLE: usize = 6;

/// The card a ring follows when it lights up under the pointer.
pub(in crate::features::browser) const CARD_GROUP: &str = "addon-card";

/// The colour behind the pictures, and the one it turns to with its card.
#[derive(Clone, Copy)]
pub(crate) struct Ring {
    rest: Hsla,
    lit: Option<Hsla>,
}

impl Ring {
    pub(crate) fn flat(rest: Hsla) -> Self {
        Self { rest, lit: None }
    }

    /// For a line on an addon's card.
    pub(in crate::features::browser) fn card(rest: Hsla, lit: Hsla) -> Self {
        Self { rest, lit: Some(lit) }
    }
}

#[derive(Debug, PartialEq)]
pub(super) enum Part {
    Text(String),
    Name(usize),
    /// Those the line has no room to name.
    Rest(String),
}

fn split(template: &str, rest: &str) -> Vec<Part> {
    let mut out = Vec::new();
    let mut left = template;
    let slots = ["{a}", "{b}", "{c}", "{others}"];
    while let Some((at, slot)) = slots
        .iter()
        .enumerate()
        .filter_map(|(i, s)| Some((left.find(s)?, i)))
        .min()
    {
        if at > 0 {
            out.push(Part::Text(left[..at].to_owned()));
        }
        out.push(match slot {
            3 => Part::Rest(rest.to_owned()),
            i => Part::Name(i),
        });
        left = &left[at + slots[slot].len()..];
    }
    if !left.is_empty() {
        out.push(Part::Text(left.to_owned()));
    }
    out
}

/// The line naming `count` publishers, in the order the language puts it.
pub(super) fn line(count: usize) -> Vec<Part> {
    let template = match count {
        0 => return Vec::new(),
        1 => tr("by {a}"),
        2 => tr("by {a} and {b}"),
        3 => tr("by {a}, {b} and {c}"),
        _ => tr("by {a}, {b} and {others}"),
    };
    let rest = count.saturating_sub(2);
    split(template, &trn(rest, "{count} other", "{count} others"))
}

/// [`line`] as plain text.
pub(crate) fn publishers_line(names: &[&str]) -> String {
    line(names.len())
        .into_iter()
        .map(|part| match part {
            Part::Text(t) | Part::Rest(t) => t,
            Part::Name(i) => names.get(i).map_or_else(String::new, |n| (*n).to_owned()),
        })
        .collect::<String>()
}

impl Shell {
    fn open_publisher(&mut self, from: Option<&str>, id: String, cx: &mut Context<Self>) {
        match from {
            Some(from) => self.browse_from_addons(from, View::Author(id), cx),
            None => self.browse(View::Author(id), cx),
        }
    }

    /// The publishers' round pictures, each overlapping the next, ringed in `ring`. `from` is the installed
    /// addon whose panel they are on.
    #[allow(clippy::too_many_arguments)]
    fn publisher_stack(
        &self,
        people: &[&Publisher],
        key: &str,
        size: f32,
        ring: Ring,
        from: Option<&str>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let step = size * 0.65;
        let outer = size + 3.;
        let width = outer + step * people.len().saturating_sub(1) as f32;
        let faces = people.iter().enumerate().rev().map(|(i, who)| {
            let (id, name, from) = (who.id.clone(), who.name.clone(), from.map(str::to_owned));
            div()
                .id(SharedString::from(format!("{key}-face-{}", who.id)))
                .absolute()
                .top_0()
                .left(px(step * i as f32))
                .p(px(1.5))
                .rounded_full()
                .bg(ring.rest)
                .when_some(ring.lit, |d, lit| d.group_hover(CARD_GROUP, move |s| s.bg(lit)))
                .cursor_pointer()
                .child(self.publisher_avatar(&who.id, &who.name, who.avatar.as_deref(), size, p))
                .tooltip(move |window, cx| Tooltip::new(name.clone()).build(window, cx))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.open_publisher(from.as_deref(), id.clone(), cx);
                }))
        });
        div()
            .relative()
            .flex_shrink_0()
            .w(px(width))
            .h(px(outer))
            .children(faces)
    }

    /// The pictures and "by A and B", each name and picture a link to that publisher.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn publisher_line(
        &self,
        people: &[&Publisher],
        key: &str,
        size: f32,
        ring: Ring,
        from: Option<&str>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let space = px(size * 0.28);
        let parts: Vec<AnyElement> = line(people.len())
            .into_iter()
            .map(|part| match part {
                Part::Text(text) => {
                    let (before, after) = (text.starts_with(' '), text.ends_with(' '));
                    div()
                        .flex_shrink_0()
                        .when(before, |d| d.ml(space))
                        .when(after, |d| d.mr(space))
                        .child(text.trim().to_owned())
                        .into_any_element()
                }
                Part::Rest(text) => {
                    let names: Vec<&str> = people.iter().skip(2).map(|p| p.name.as_str()).collect();
                    let tip = names.join(", ");
                    div()
                        .id(SharedString::from(format!("{key}-rest")))
                        .flex_shrink_0()
                        .child(text)
                        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                        .into_any_element()
                }
                Part::Name(i) => {
                    let Some(who) = people.get(i) else {
                        return div().into_any_element();
                    };
                    let (id, from) = (who.id.clone(), from.map(str::to_owned));
                    div()
                        .id(SharedString::from(format!("{key}-name-{}", who.id)))
                        .map(|d| {
                            if who.name.chars().count() > KEPT_WHOLE {
                                d.min_w(px(size * 2.5)).truncate()
                            } else {
                                d.flex_shrink_0()
                            }
                        })
                        .cursor_pointer()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(p.text)
                        .hover(move |s| s.text_color(p.accent).underline())
                        .child(who.name.clone())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.open_publisher(from.as_deref(), id.clone(), cx);
                        }))
                        .into_any_element()
                }
            })
            .collect();
        h_flex()
            .min_w_0()
            .gap(px(6.))
            .items_center()
            .text_size(font_px(size))
            .text_color(p.text_muted)
            .whitespace_nowrap()
            .overflow_hidden()
            .child(self.publisher_stack(people, key, size + 4., ring, from, p, cx))
            .child(h_flex().min_w_0().overflow_hidden().children(parts))
    }
}

#[cfg(test)]
mod tests {
    use super::{Part, line, publishers_line, split};

    #[test]
    fn names_one_to_four_publishers() {
        assert_eq!(publishers_line(&["Ana"]), "by Ana");
        assert_eq!(publishers_line(&["Ana", "Bo"]), "by Ana and Bo");
        assert_eq!(publishers_line(&["Ana", "Bo", "Cy"]), "by Ana, Bo and Cy");
        assert_eq!(
            publishers_line(&["Ana", "Bo", "Cy", "Di"]),
            "by Ana, Bo and 2 others"
        );
        assert_eq!(
            publishers_line(&["Venturi Studios", "Swofty"]),
            "by Venturi Studios and Swofty"
        );
        assert_eq!(publishers_line(&[]), "");
    }

    #[test]
    fn keeps_the_order_and_names_braces_as_they_are() {
        assert_eq!(publishers_line(&["{b}", "Bo"]), "by {b} and Bo");
        let names: Vec<usize> = line(3)
            .into_iter()
            .filter_map(|p| match p {
                Part::Name(i) => Some(i),
                _ => None,
            })
            .collect();
        assert_eq!(names, [0, 1, 2]);
    }

    #[test]
    fn a_language_may_put_the_names_first() {
        assert_eq!(
            split("{a} and {others} by", "2 more"),
            [
                Part::Name(0),
                Part::Text(" and ".into()),
                Part::Rest("2 more".into()),
                Part::Text(" by".into()),
            ]
        );
    }
}
