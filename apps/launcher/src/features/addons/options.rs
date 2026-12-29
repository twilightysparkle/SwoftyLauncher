use super::panel_fit::overflows;
use crate::shell::{Shell, SliderSlot};
use crate::ui::Toggle;
use crate::ui::kit::{DisplayText, heading, muted};
use crate::ui::motion::{Enter, Motion};
use crate::ui::scale::{Hit, ctl, font_px, line_px, px};
use crate::ui::theme::Palette;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::{Disableable, Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::addons::settings::{OnAddons, option_sections};
use swofty_core::manifest::{AddonManifest, AddonOption, Binds, OptionType};
use swofty_i18n::{fill, tr};

struct Parts {
    title: String,
    hint: Option<(String, Hsla)>,
    desc: Option<String>,
    control: AnyElement,
}

impl Shell {
    /// Loose settings keep the slider cards first. Within a section, keep the author's order.
    pub(crate) fn options_panel(
        &self,
        man: &AddonManifest,
        width: f32,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let on = self.lib().on();
        let visible = on.visible_options(&self.lib().profile, man);
        let card_cols = (((width + 12.) / (160. + 12.)).floor() as usize).clamp(1, 4);
        let row_cols = if width >= 720. { 2 } else { 1 };
        let line_w = match row_cols {
            1 => width,
            _ => (width - 40.) / 2.,
        };
        let mut panel = v_flex().gap(px(22.)).child(
            h_flex()
                .items_baseline()
                .justify_between()
                .gap(px(12.))
                .pb(px(12.))
                .border_b_1()
                .border_color(p.border)
                .child(heading(tr("Settings"), 26.)),
        );
        let closed = self.prefs.collapsed_addon_sections.get(&man.id);
        for (section, mut options) in option_sections(&visible, |o| o.section.as_deref()) {
            if let Some(name) = section {
                let collapsed = closed.is_some_and(|set| set.contains(name));
                panel = panel.child(section_header(&man.id, name, options.len(), collapsed, p, cx));
                if collapsed {
                    continue;
                }
            } else {
                options.sort_by_key(|o| o.kind != OptionType::Slider);
            }
            let slider = |o: &AddonOption| o.kind == OptionType::Slider;
            for batch in options.chunk_by(|a, b| slider(a) == slider(b)) {
                let cards = slider(batch[0]);
                let cells = batch
                    .iter()
                    .map(|o| {
                        let parts = self.setting_parts(man, o, &on, p, cx);
                        if cards {
                            self.slider_card(man, o, parts, p, cx)
                        } else {
                            self.setting_line(format!("{}.{}", man.id, o.id), parts, line_w, p, cx)
                        }
                    })
                    .collect();
                let (cols, gap, row_gap) = if cards {
                    (card_cols, 12., 12.)
                } else {
                    (row_cols, 40., 0.)
                };
                let tag = match section {
                    Some(_) => format!("opt-section-{}-{}", man.id, batch[0].id),
                    None if cards => format!("opt-cards-{}", man.id),
                    None => format!("opt-rows-{}", man.id),
                };
                panel = panel.child(grid(cells, cols, gap, row_gap, &tag));
            }
        }
        panel
    }

    fn setting_parts(
        &self,
        man: &AddonManifest,
        o: &AddonOption,
        on: &OnAddons,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Parts {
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
            (None, Binds::Native) => Some((tr("Applies live").to_owned(), p.text_placeholder)),
            (None, Binds::Db) => Some((tr("After rebuild").to_owned(), p.text_placeholder)),
        };
        let value = on.value(&self.lib().profile, man, o);
        let hint = if o.kind == OptionType::Action {
            None
        } else if o.kind == OptionType::Keybind
            && let Some(other) = self.lib().profile.binding_conflict(man, &o.id, &value)
        {
            Some((
                fill(
                    tr("Also assigned to {action}"),
                    &[("action", other.title().to_owned())],
                ),
                p.warning,
            ))
        } else if o.graph.is_some() && !locked {
            Some((tr("Live preview in game").to_owned(), p.text_placeholder))
        } else {
            hint
        };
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
            OptionType::Keybind => self.binding_control(man, o, &value, cx),
            OptionType::Action => div()
                .text_size(font_px(13.))
                .text_color(p.text_muted)
                .child(tr("In game only"))
                .into_any_element(),
            OptionType::Slider => self.slider(&key, locked, cx),
            OptionType::Text => div()
                .max_w(px(260.))
                .text_size(font_px(13.))
                .text_color(p.text_muted)
                .child(o.text(&value))
                .into_any_element(),
        };
        Parts {
            title: o.title().to_owned(),
            hint,
            desc: o.description.clone(),
            control,
        }
    }

    fn slider_card(
        &self,
        man: &AddonManifest,
        o: &AddonOption,
        parts: Parts,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let key = format!("{}.{}", man.id, o.id);
        let value = self.lib().on().value(&self.lib().profile, man, o);
        let text = self.slider_text(&key, o, &value, cx);
        let size = match text.chars().count() {
            0..=4 => 56.,
            5..=8 => 34.,
            _ => 22.,
        };
        v_flex()
            .size_full()
            .p(px(16.))
            .gap(px(4.))
            .rounded(px(12.))
            .bg(p.background)
            .child(
                div()
                    .text_size(font_px(16.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(parts.title),
            )
            .child(div().h(px(62.)).flex().items_center().display(size).child(text))
            .child(parts.control)
            .children(
                parts
                    .hint
                    .map(|(t, c)| div().text_size(font_px(12.)).text_color(c).child(t)),
            )
            .children(parts.desc.map(|d| {
                div()
                    .text_size(font_px(13.))
                    .line_height(line_px(19.))
                    .text_color(p.text_muted)
                    .child(d)
            }))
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

    fn slider_text(
        &self,
        key: &str,
        o: &AddonOption,
        value: &serde_json::Value,
        cx: &mut Context<Self>,
    ) -> String {
        let Some(slot) = self.sliders.get(key) else {
            return o.text(value);
        };
        let at = slot.state.read(cx).value().start().round().max(0.) as usize;
        o.states()
            .get(at)
            .map_or_else(|| o.text(value), |s| s.text.clone())
    }

    pub(super) fn slider(&self, key: &str, locked: bool, _cx: &mut Context<Self>) -> AnyElement {
        let Some(slot) = self.sliders.get(key) else {
            return div().into_any_element();
        };
        div()
            .w_full()
            .h(px(28.))
            .child(
                Slider::new(&slot.state)
                    .disabled(self.vanilla() || locked)
                    .w_full(),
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

fn section_header(
    id: &str,
    name: &str,
    count: usize,
    collapsed: bool,
    p: Palette,
    cx: &mut Context<Shell>,
) -> Stateful<Div> {
    let arrow = if collapsed {
        IconName::ChevronRight
    } else {
        IconName::ChevronDown
    };
    let addon = id.to_owned();
    let title = name.to_owned();
    h_flex()
        .id(SharedString::from(format!("opt-header-{addon}-{title}")))
        .role(Role::Button)
        .aria_label(title.clone())
        .aria_expanded(!collapsed)
        .tab_index(0)
        .items_center()
        .gap(px(8.))
        .min_h(ctl(36.))
        .px(px(6.))
        .rounded(px(6.))
        .border_2()
        .border_color(transparent_black())
        .cursor_pointer()
        .hover(move |s| s.bg(p.hover))
        .focus_visible(|s| s.border_color(p.accent_hover))
        .child(Icon::new(arrow).size(px(16.)).text_color(p.text_muted))
        .child(heading(title.clone(), 18.).min_w_0().truncate())
        .child(muted(count.to_string(), p))
        .on_click(cx.listener(move |this, _, window, cx| {
            let mut config = this.store.config();
            config.set_addon_section_collapsed(&addon, &title, !collapsed);
            this.save_config_toast(&config, window, cx);
            this.prefs.collapsed_addon_sections = config.collapsed_addon_sections;
            cx.notify();
        }))
}

/// How many lines of a setting's description show before More.
const SETTING_LINES: usize = 2;

impl Shell {
    fn setting_line(
        &self,
        key: String,
        parts: Parts,
        width: f32,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let desc = parts.desc.filter(|d| !d.trim().is_empty()).map(|text| {
            let long = overflows(&text, width * 13. / 14., SETTING_LINES);
            let open = self.addons.more_settings.contains(&key);
            let more = long.then(|| {
                div()
                    .id(SharedString::from(format!("setting-more-{key}")))
                    .cursor_pointer()
                    .text_size(font_px(12.))
                    .text_color(p.accent)
                    .hover(move |s| s.text_color(p.accent_hover))
                    .child(if open { tr("Less") } else { tr("More") })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.addons.more_settings.remove(&key) {
                            this.addons.more_settings.insert(key.clone());
                        }
                        cx.notify();
                    }))
            });
            v_flex()
                .w_full()
                .items_start()
                .gap(px(2.))
                .child(
                    div()
                        .w_full()
                        .text_size(font_px(14.))
                        .line_height(line_px(20.))
                        .text_color(p.text_muted)
                        .when(long && !open, |d| d.line_clamp(SETTING_LINES).text_ellipsis())
                        .child(text),
                )
                .children(more)
        });
        v_flex()
            .gap(px(6.))
            .py(px(12.))
            .border_b_1()
            .border_color(p.border_variant)
            .child(
                h_flex()
                    .items_center()
                    .gap(px(16.))
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .flex_wrap()
                            .items_baseline()
                            .gap_x(px(8.))
                            .child(
                                div()
                                    .text_size(font_px(16.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(parts.title),
                            )
                            .children(
                                parts
                                    .hint
                                    .map(|(t, c)| div().text_size(font_px(12.)).text_color(c).child(t)),
                            ),
                    )
                    .child(div().flex_shrink_0().child(parts.control)),
            )
            .children(desc)
            .into_any_element()
    }
}

fn grid(cells: Vec<AnyElement>, cols: usize, gap: f32, _row_gap: f32, tag: &str) -> Div {
    let mut rows = Vec::new();
    let mut nth = 0;
    let mut it = cells.into_iter();
    loop {
        let mut row: Vec<AnyElement> = it.by_ref().take(cols).collect();
        if row.is_empty() {
            break;
        }
        while row.len() < cols {
            row.push(div().into_any_element());
        }
        rows.push(
            h_flex()
                .gap(px(gap))
                .items_stretch()
                .children(row.into_iter().map(|c| {
                    nth += 1;
                    div()
                        .flex_1()
                        .flex_basis(px(0.))
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(c)
                        .enter_nth(
                            SharedString::from(format!("{tag}-{nth}")),
                            nth - 1,
                            Enter::Rise(6.),
                        )
                })),
        );
    }
    v_flex()
        .gap(px(if cols > 1 && gap < 20. { gap } else { 0. }))
        .children(rows)
}
