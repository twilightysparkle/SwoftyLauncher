//! The car comparison over the Car performance section: one part at a time, each of its stats as a bar per F1 team
//! in the team's colour, the best team's score picked out. And the − and + buttons of the section's table, on each
//! stat's score and on each car's part.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Disableable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::games::f1_manager_24::career::{CarStat, View, sections};
use swofty_i18n::{tr, trf};

use super::{column_width, team_colour};
use crate::shell::Shell;
use crate::ui::Segmented;
use crate::ui::scale::{self, Hit, font_px, px};
use crate::ui::theme::{Palette, ScrollArea};

const CARD_W: f32 = 250.;
const NAME_W: f32 = 92.;
const BAR_H: f32 = 8.;
const STEP: f64 = 5.;
const SHIFT_STEP: f64 = 25.;
const STEP_W: f32 = 24.;
const SCORE_W: f32 = 72.;

/// One click of a − or + button: the row it was on, whether it moves every stat of the row's part, and by how much.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Click {
    pub(crate) row: i64,
    pub(crate) whole_part: bool,
    pub(crate) by: f64,
}

/// Applies the waiting clicks in the order made, once there is a career to apply them to.
pub(super) fn run_clicks<C>(
    clicks: &mut Vec<Click>,
    career: Option<&mut C>,
    mut apply: impl FnMut(&mut C, Click),
) {
    let Some(career) = career else {
        return;
    };
    for click in clicks.drain(..) {
        apply(career, click);
    }
}

fn step_by(up: bool, shift: bool) -> f64 {
    let step = if shift { SHIFT_STEP } else { STEP };
    if up { step } else { -step }
}

/// Whether a − or + button has anything to move: one of the scores of `rows` isn't at that limit yet.
fn movable(view: &View, rows: std::ops::Range<usize>, up: bool) -> bool {
    let Some(score) = view.field("value") else {
        return false;
    };
    view.rows[rows]
        .iter()
        .filter_map(|r| r.cells[score].value.real())
        .any(|v| sections::stepped(v, step_by(up, false)) != v)
}

/// The room one button takes in the table.
fn step_width() -> f32 {
    STEP_W * scale::control()
}

/// The room the − and + buttons of a cell take together.
pub(super) fn buttons_width() -> f32 {
    2. * step_width()
}

/// The width of a column of a section's table: the Score column of Car performance holds its buttons too.
pub(super) fn width(section: &str, key: &str, kind: sections::Kind) -> f32 {
    match (section, key) {
        ("car", "value") => SCORE_W + buttons_width(),
        _ => column_width(kind),
    }
}

fn tip(whole_part: bool, up: bool) -> String {
    match (whole_part, up) {
        (false, false) => trf!(
            "Lower the score by {step}, or by {big} with Shift",
            step = STEP,
            big = SHIFT_STEP
        ),
        (false, true) => trf!(
            "Raise the score by {step}, or by {big} with Shift",
            step = STEP,
            big = SHIFT_STEP
        ),
        (true, false) => trf!(
            "Lower every stat of this part by {step}, or by {big} with Shift",
            step = STEP,
            big = SHIFT_STEP
        ),
        (true, true) => trf!(
            "Raise every stat of this part by {step}, or by {big} with Shift",
            step = STEP,
            big = SHIFT_STEP
        ),
    }
}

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
    /// A Score or Part cell of the Car performance table between its − and + buttons. A Part cell has them only on
    /// the first row shown of each car's part (`buttons`), and keeps their room on the others.
    pub(super) fn career_step_cell(
        &self,
        view: &View,
        at: usize,
        whole_part: bool,
        buttons: bool,
        cell: AnyElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let row = view.rows[at].id;
        let rows = match whole_part {
            true => sections::part_rows(view, at),
            false => at..at + 1,
        };
        let button = |up: bool, cx: &mut Context<Self>| {
            if !buttons {
                return div().w(px(step_width())).flex_shrink_0().into_any_element();
            }
            let movable = movable(view, rows.clone(), up);
            let why = self.save_editor.why_not();
            let id = format!(
                "career-step-{}-{}-{row}",
                if whole_part { "part" } else { "stat" },
                if up { "up" } else { "down" }
            );
            div()
                .w(px(step_width()))
                .flex_shrink_0()
                .child(
                    Button::new(SharedString::from(id))
                        .ghost()
                        .tap_xs()
                        .compact()
                        .icon(if up { IconName::Plus } else { IconName::Minus })
                        .disabled(!movable || !self.save_editor.steppable())
                        .tooltip(why.map_or_else(|| tip(whole_part, up), str::to_owned))
                        .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                            let by = step_by(up, e.modifiers().shift);
                            this.career_step(Click { row, whole_part, by }, cx);
                        })),
                )
                .into_any_element()
        };
        h_flex()
            .flex_shrink_0()
            .h_full()
            .items_center()
            .child(button(false, cx))
            .child(cell)
            .child(button(true, cx))
            .into_any_element()
    }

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
    fn a_click_is_a_small_step_and_a_bigger_one_with_shift() {
        assert_eq!(step_by(true, false), 5.);
        assert_eq!(step_by(false, false), -5.);
        assert_eq!(step_by(true, true), 25.);
        assert_eq!(step_by(false, true), -25.);
        assert_eq!(sections::stepped(998., 5.), sections::SCORE_MAX);
        assert_eq!(sections::stepped(3., -5.), 0.);
        assert_eq!(sections::stepped(1000., 5.), 1000.);
        assert_eq!(sections::stepped(1200., 5.), 1200.);
    }

    #[test]
    fn clicks_made_while_the_save_is_written_all_run_after_it() {
        let click = |row| Click {
            row,
            whole_part: false,
            by: 5.,
        };
        let mut waiting = vec![click(1), click(2), click(1)];
        let mut ran: Vec<i64> = Vec::new();
        run_clicks(&mut waiting, None::<&mut Vec<i64>>, |ran, c| ran.push(c.row));
        assert_eq!(waiting.len(), 3);
        run_clicks(&mut waiting, Some(&mut ran), |ran, c| ran.push(c.row));
        assert_eq!(ran, [1, 2, 1]);
        assert!(waiting.is_empty());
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
