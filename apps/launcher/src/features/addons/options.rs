use crate::shell::{Shell, SliderSlot};
use crate::ui::Toggle;
use crate::ui::scale::{Hit, px};
use crate::ui::theme::Palette;
use gpui_kit::component::button::Button;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::{Disableable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::addons::settings::OnAddons;
use swofty_core::manifest::{AddonManifest, AddonOption, Binds, OptionType};
use swofty_i18n::{fill, tr};

impl Shell {
    /// An addon's settings, one cell each in one column or `two`, under a line saying when changes apply
    /// and Reset to defaults.
    pub(crate) fn options_panel(
        &self,
        man: &AddonManifest,
        two: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let customised = !self.vanilla() && self.lib().profile.options.contains_key(&man.id);
        let reset = customised.then(|| {
            let man = man.clone();
            div()
                .id(SharedString::from(format!("reset-{}", man.id)))
                .flex_shrink_0()
                .cursor_pointer()
                .text_size(px(12.))
                .text_color(p.text_muted)
                .hover(move |s| s.text_color(p.text))
                .child(tr("Reset to defaults"))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.update_profile(window, cx, |p| p.reset_options(&man).map(drop))
                }))
        });
        let binds = usual(man.options.iter().map(|o| o.binds));
        let applies = binds.map(|b| match b {
            Binds::Native => tr("Changes apply live"),
            Binds::Db => tr("Changes apply after a rebuild"),
        });
        let on = self.lib().on();
        let two = two && man.options.len() > 1;
        let style = RowStyle {
            usual: binds,
            stacked: two,
        };
        let mut cells = man
            .options
            .iter()
            .map(|o| self.setting_row(man, o, &on, style, p, cx));
        let mut rows: Vec<Div> = Vec::new();
        while let Some(cell) = cells.next() {
            let row = h_flex()
                .items_stretch()
                .when(!rows.is_empty(), |d| {
                    d.border_t_1().border_color(p.border_variant)
                })
                .child(div().flex_1().flex_basis(px(0.)).min_w_0().child(cell));
            let row = match two {
                true => row.child(
                    div()
                        .flex_1()
                        .flex_basis(px(0.))
                        .min_w_0()
                        .border_l_1()
                        .border_color(p.border_variant)
                        .children(cells.next()),
                ),
                false => row,
            };
            rows.push(row);
        }
        v_flex()
            .gap(px(8.))
            .when(applies.is_some() || reset.is_some(), |d| {
                d.child(
                    h_flex()
                        .gap(px(12.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(12.))
                                .text_color(p.text_placeholder)
                                .children(applies),
                        )
                        .children(reset),
                )
            })
            .child(
                v_flex()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(p.border_variant)
                    .children(rows),
            )
    }

    /// One setting: its title and control on one line, a note when it is held back or applies differently
    /// from most of the addon's settings, and its description under them.
    pub(super) fn setting_row(
        &self,
        man: &AddonManifest,
        o: &AddonOption,
        on: &OnAddons,
        style: RowStyle,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let key = format!("{}.{}", man.id, o.id);
        let pending = !self.vanilla() && self.lib().rebuild.contains(&key);
        let needs = on.missing(o).map(|n| {
            let name = self
                .lib()
                .addons
                .iter()
                .find(|a| a.manifest.id == n.id)
                .map_or_else(|| n.id.clone(), |a| a.manifest.name.clone());
            let addon = match n.version.comparators.is_empty() {
                true => name,
                false => format!("{name} {}", n.version),
            };
            fill(tr("Off: needs {addon} on"), &[("addon", addon)])
        });
        let locked = needs.is_some();
        let hint = match (needs, o.binds) {
            (Some(text), _) => Some((text, p.warning)),
            (None, Binds::Db) if pending => Some((tr("Rebuilds on next launch").to_owned(), p.warning)),
            (None, b) if style.usual == Some(b) => None,
            (None, Binds::Native) => Some((tr("Applies live").to_owned(), p.text_placeholder)),
            (None, Binds::Db) => Some((tr("Applies after a rebuild").to_owned(), p.text_placeholder)),
        };
        let value = on.value(&self.lib().profile, man, o);
        let wide = o.kind == OptionType::Slider || (style.stacked && o.kind == OptionType::Choice);
        let control = match o.kind {
            OptionType::Toggle => {
                let (man, id) = (man.clone(), o.id.clone());
                Toggle::new(format!("setting-{key}"), value == true)
                    .disabled(self.vanilla() || locked)
                    .on_change(cx.listener(move |this, on: &bool, window, cx| {
                        this.update_profile(window, cx, |p| p.set_option(&man, &id, (*on).into()).map(drop))
                    }))
                    .into_any_element()
            }
            OptionType::Choice => self.choice(&key, man, o, &value, locked, cx),
            OptionType::Slider => self.slider(&key, o, &value, locked, p, cx),
            OptionType::Text => div()
                .max_w(px(260.))
                .text_size(px(12.))
                .text_color(p.text_muted)
                .child(o.text(&value))
                .into_any_element(),
        };
        let (beside, under) = match wide {
            true => (None, Some(control)),
            false => (Some(control), None),
        };
        v_flex()
            .size_full()
            .px(px(12.))
            .py(px(10.))
            .gap(px(6.))
            .child(
                h_flex()
                    .gap(px(12.))
                    .items_start()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(1.))
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(o.title().to_owned()),
                            )
                            .children(
                                hint.map(|(text, color)| {
                                    div().text_size(px(12.)).text_color(color).child(text)
                                }),
                            ),
                    )
                    .children(beside.map(|c| div().flex_shrink_0().child(c))),
            )
            .when_some(o.description.clone(), |d, t| {
                d.child(
                    div()
                        .text_size(px(12.))
                        .line_height(px(18.))
                        .text_color(p.text_muted)
                        .child(t),
                )
            })
            .children(under)
            .into_any_element()
    }

    pub(super) fn choice(
        &self,
        key: &str,
        man: &AddonManifest,
        o: &AddonOption,
        value: &serde_json::Value,
        locked: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let states = o.states();
        let current = o.index(value);
        let shell = cx.entity().downgrade();
        let (man, id) = (man.clone(), o.id.clone());
        Button::new(SharedString::from(format!("setting-{key}")))
            .outline()
            .tap_sm()
            .min_w(px(168.))
            .label(o.text(value))
            .dropdown_caret(true)
            .disabled(self.vanilla() || locked)
            .dropdown_menu_with_anchor(Anchor::TopRight, move |mut menu, _, _| {
                for (i, s) in states.iter().enumerate() {
                    let (shell, man, id, v) = (shell.clone(), man.clone(), id.clone(), s.value.clone());
                    menu = menu.item(
                        PopupMenuItem::new(s.text.clone())
                            .checked(current == Some(i))
                            .on_click(move |_, window, cx| {
                                let v = v.clone();
                                shell
                                    .update(cx, |this, cx| {
                                        this.update_profile(window, cx, |p| {
                                            p.set_option(&man, &id, v).map(drop)
                                        })
                                    })
                                    .ok();
                            }),
                    );
                }
                menu
            })
            .into_any_element()
    }

    pub(super) fn slider(
        &self,
        key: &str,
        o: &AddonOption,
        value: &serde_json::Value,
        locked: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(slot) = self.sliders.get(key) else {
            return div().into_any_element();
        };
        let at = slot.state.read(cx).value().start().round().max(0.) as usize;
        let text = o
            .states()
            .get(at)
            .map_or_else(|| o.text(value), |s| s.text.clone());
        h_flex()
            .w_full()
            .max_w(px(360.))
            .h(px(28.))
            .gap(px(12.))
            .child(
                Slider::new(&slot.state)
                    .disabled(self.vanilla() || locked)
                    .flex_1(),
            )
            .child(
                div()
                    .w(px(48.))
                    .flex_shrink_0()
                    .flex()
                    .justify_end()
                    .text_size(px(13.))
                    .text_color(p.text)
                    .child(text),
            )
            .into_any_element()
    }

    pub(crate) fn sync_sliders(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(m) = self
            .navigation
            .open_addon
            .as_ref()
            .and_then(|id| self.lib().addons.iter().find(|m| &m.manifest.id == id))
        else {
            return;
        };
        let man = m.manifest.clone();
        for o in man.options.iter().filter(|o| o.kind == OptionType::Slider) {
            let key = format!("{}.{}", man.id, o.id);
            let at = o.index(&self.lib().profile.option(&man, o)).unwrap_or(0);
            if let Some(slot) = self.sliders.get_mut(&key) {
                if slot.synced != at {
                    slot.synced = at;
                    slot.state.update(cx, |s, cx| s.set_value(at as f32, window, cx));
                }
                continue;
            }
            let last = o.states().len().saturating_sub(1) as f32;
            let state = cx.new(|_| {
                SliderState::new()
                    .min(0.)
                    .max(last)
                    .step(1.)
                    .default_value(at as f32)
            });
            let (man, id) = (man.clone(), o.id.clone());
            let changes = cx.subscribe_in(&state, window, move |this, _, ev: &SliderEvent, window, cx| {
                let SliderEvent::Release(v) = ev else {
                    return;
                };
                let at = v.start().round().max(0.) as usize;
                let Some(state) = man
                    .options
                    .iter()
                    .find(|o| o.id == id)
                    .and_then(|o| o.states().into_iter().nth(at))
                else {
                    return;
                };
                this.update_profile(window, cx, |p| p.set_option(&man, &id, state.value).map(drop));
            });
            self.sliders.insert(
                key,
                SliderSlot {
                    state,
                    synced: at,
                    _changes: changes,
                },
            );
        }
    }
}

/// How a list of settings draws each one.
#[derive(Clone, Copy)]
pub(super) struct RowStyle {
    /// When most of the addon's settings apply, which the list says once instead of on each row.
    usual: Option<Binds>,
    /// In a narrow column: a choice goes under the description, like a slider.
    stacked: bool,
}

/// The value most items have, the first of those tied, or nothing when there are none.
fn usual<T: PartialEq + Copy>(items: impl IntoIterator<Item = T>) -> Option<T> {
    let mut counts: Vec<(T, usize)> = Vec::new();
    for item in items {
        match counts.iter_mut().find(|(t, _)| *t == item) {
            Some((_, n)) => *n += 1,
            None => counts.push((item, 1)),
        }
    }
    counts
        .iter()
        .fold(None, |best: Option<(T, usize)>, &(t, n)| match best {
            Some((_, m)) if m >= n => best,
            _ => Some((t, n)),
        })
        .map(|(t, _)| t)
}

#[cfg(test)]
mod tests {
    use super::usual;
    use swofty_core::manifest::Binds;

    #[test]
    fn the_note_names_when_most_settings_apply() {
        assert_eq!(usual([Binds::Db, Binds::Db]), Some(Binds::Db));
        assert_eq!(usual([Binds::Native]), Some(Binds::Native));
        assert_eq!(usual([Binds::Native, Binds::Db, Binds::Db]), Some(Binds::Db));
        assert_eq!(usual([Binds::Native, Binds::Db]), Some(Binds::Native));
        assert_eq!(usual(Vec::<Binds>::new()), None);
    }
}
