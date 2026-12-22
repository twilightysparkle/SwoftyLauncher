//! The car comparison over the Car performance section: one part at a time, each of its stats as a bar per F1 team
//! in the team's colour, the best team's score picked out.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::games::f1_manager_24::career::CarStat;
use swofty_i18n::tr;

use super::team_colour;
use crate::shell::Shell;
use crate::ui::Segmented;
use crate::ui::scale::{font_px, px};
use crate::ui::theme::{Palette, ScrollArea};

const CARD_W: f32 = 250.;
const NAME_W: f32 = 92.;
const BAR_H: f32 = 8.;

/// The parts the stats belong to, in the game's order.
pub(super) fn parts(stats: &[CarStat]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for s in stats {
        if !out.contains(&s.part) {
            out.push(s.part.clone());
        }
    }
    out
}

impl Shell {
    pub(super) fn career_car_chart(&self, p: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let open = self.save_editor.open.as_ref()?;
        if open.car.is_empty() {
            return None;
        }
        let all = parts(&open.car);
        let part = open
            .car_part
            .clone()
            .filter(|c| all.contains(c))
            .or_else(|| all.first().cloned())?;
        let shell = cx.entity().downgrade();
        let mut picker = Segmented::new("career-car-part", p);
        for name in &all {
            let shell = shell.clone();
            let pick = name.clone();
            picker = picker.item(name.clone(), *name == part, move |_, cx| {
                let pick = pick.clone();
                shell.update(cx, |this, cx| this.career_car_part(pick, cx)).ok();
            });
        }
        let cards: Vec<AnyElement> = open
            .car
            .iter()
            .filter(|s| s.part == part)
            .map(|s| self.career_car_card(s, p))
            .collect();
        Some(
            v_flex()
                .min_h_0()
                .max_h(relative(0.5))
                .gap(px(10.))
                .pb(px(14.))
                .child(
                    h_flex()
                        .id("career-car-parts")
                        .flex_shrink_0()
                        .overflow_x_scroll()
                        .child(picker),
                )
                .child(
                    v_flex().flex_1().min_h_0().scroll_y("career-car-chart").child(
                        h_flex()
                            .id("career-car-cards")
                            .overflow_x_scroll()
                            .gap(px(12.))
                            .items_start()
                            .children(cards),
                    ),
                )
                .into_any_element(),
        )
    }

    fn career_car_card(&self, stat: &CarStat, p: Palette) -> AnyElement {
        let best = stat.teams.iter().map(|(_, v)| *v).fold(f64::MIN, f64::max);
        let open = self.save_editor.open.as_ref();
        let rows = stat.teams.iter().map(|(team, score)| {
            let info = open.and_then(|o| o.team(*team));
            let name = info.map_or_else(|| team.to_string(), |t| t.name.clone());
            let colour = team_colour(info, p.accent);
            let top = (*score - best).abs() < 0.05;
            let fill = (score / 100.).clamp(0., 1.) as f32;
            h_flex()
                .gap(px(8.))
                .items_center()
                .h(px(16.))
                .child(
                    div()
                        .w(px(NAME_W))
                        .flex_shrink_0()
                        .truncate()
                        .text_size(font_px(11.))
                        .text_color(p.text_muted)
                        .child(name),
                )
                .child(
                    div()
                        .flex_1()
                        .h(px(BAR_H))
                        .rounded(px(BAR_H / 2.))
                        .bg(p.hover)
                        .child(
                            div()
                                .h_full()
                                .w(relative(fill))
                                .rounded(px(BAR_H / 2.))
                                .bg(colour),
                        ),
                )
                .child(
                    div()
                        .w(px(34.))
                        .flex_shrink_0()
                        .text_right()
                        .text_size(font_px(11.))
                        .font_weight(FontWeight::MEDIUM)
                        .when(top, |d| d.text_color(p.success))
                        .when(!top, |d| d.text_color(p.text))
                        .child(format!("{score:.1}")),
                )
        });
        v_flex()
            .w(px(CARD_W))
            .flex_shrink_0()
            .gap(px(4.))
            .p(px(12.))
            .rounded(px(10.))
            .border_1()
            .border_color(p.border_variant)
            .bg(p.surface)
            .child(
                h_flex()
                    .pb(px(4.))
                    .child(
                        div()
                            .flex_1()
                            .text_size(font_px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(stat.stat.clone()),
                    )
                    .child(
                        div()
                            .text_size(font_px(11.))
                            .text_color(p.text_placeholder)
                            .child(tr("of 100")),
                    ),
            )
            .children(rows)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn stat(part: &str, name: &str) -> CarStat {
        CarStat {
            part: part.into(),
            stat: name.into(),
            teams: vec![(1, 50.)],
        }
    }

    #[test]
    fn parts_keep_the_order_their_stats_come_in() {
        let stats = [
            stat("Engine", "Power"),
            stat("Engine", "Fuel Efficiency"),
            stat("ERS", "Durability"),
            stat("Front Wing", "Drag Reduction"),
        ];
        assert_eq!(parts(&stats), ["Engine", "ERS", "Front Wing"]);
    }
}
