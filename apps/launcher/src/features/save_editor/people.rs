//! Drivers and staff as cards grouped by team: a face in the team's colour, the average of their ratings, their
//! seat and contract; a card opens every field of the person to edit, and up to four people compare side by side.

use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Disableable, Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::games::f1_manager_24::career::{Cell, RowView, TeamInfo, View, names};
use swofty_i18n::{tr, trf, trn};

use super::{EditAt, initials, team_colour};
use crate::shell::Shell;
use crate::ui::scale::{Hit, font_px, px};
use crate::ui::theme::Palette;
use crate::ui::{EmptyState, label, tag};

const CARD_W: f32 = 250.;
const GAP: f32 = 12.;
const PANEL_W: f32 = 400.;
const FIELD_W: f32 = 190.;

/// The fields of a person's panel, by group; ratings follow.
const PROFILE: [&str; 7] = ["first", "last", "code", "number", "country", "born", "age"];
const CONTRACT: [&str; 8] = [
    "team",
    "series",
    "seat",
    "salary",
    "until",
    "next_team",
    "next_salary",
    "next_until",
];
const STATUS: [&str; 7] = [
    "retired",
    "retires_at",
    "mentality",
    "improvability",
    "aggression",
    "marketability",
    "licence",
];

/// A group of cards: a team, the people without one, or the retired.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Group {
    Team(i64),
    Free,
    Retired,
}

/// The people of a section grouped as the page shows them: the teams in the game's order, then those without a
/// team, then the retired; each group keeps the section's order.
pub(crate) fn groups(view: &View, teams: &[TeamInfo], shown: &[usize]) -> Vec<(Group, Vec<usize>)> {
    let team_at = view.field("team");
    let retired_at = view.field("retired");
    let mut by: HashMap<Group, Vec<usize>> = HashMap::new();
    for &i in shown {
        let row = &view.rows[i];
        let retired = retired_at.and_then(|f| row.cells[f].value.int()).unwrap_or(0) != 0;
        let team = team_at.and_then(|f| row.cells[f].value.int());
        let group = match (retired, team) {
            (true, _) => Group::Retired,
            (false, Some(t)) => Group::Team(t),
            (false, None) => Group::Free,
        };
        by.entry(group).or_default().push(i);
    }
    let mut order: Vec<Group> = teams.iter().map(|t| Group::Team(t.id)).collect();
    let mut unknown: Vec<Group> = by
        .keys()
        .filter(|g| matches!(g, Group::Team(_)) && !order.contains(g))
        .cloned()
        .collect();
    unknown.sort_by_key(|g| match g {
        Group::Team(t) => *t,
        _ => 0,
    });
    order.extend(unknown);
    order.push(Group::Free);
    order.push(Group::Retired);
    order
        .into_iter()
        .filter_map(|g| by.remove(&g).map(|rows| (g, rows)))
        .collect()
}

/// The ratings of a person as (field index, label, value): every `stat…` field.
pub(crate) fn ratings<'a>(view: &'a View, row: &'a RowView) -> Vec<(usize, &'a str, Option<i64>)> {
    view.fields
        .iter()
        .enumerate()
        .filter(|(_, f)| f.key.starts_with("stat"))
        .map(|(i, f)| (i, f.label.as_str(), row.cells[i].value.int()))
        .collect()
}

/// The average of a person's ratings, rounded.
pub(crate) fn average(view: &View, row: &RowView) -> Option<i64> {
    let values: Vec<i64> = ratings(view, row).into_iter().filter_map(|(_, _, v)| v).collect();
    (!values.is_empty()).then(|| (values.iter().sum::<i64>() as f64 / values.len() as f64).round() as i64)
}

/// The colour a 0–100 rating shows in: green for the best, amber for the middle, red for the weakest.
fn rating_colour(value: i64, p: Palette) -> Hsla {
    match value {
        85.. => p.success,
        70..85 => p.tab_editor,
        55..70 => p.warning,
        _ => p.error,
    }
}

fn text_of<'a>(view: &View, row: &'a RowView, key: &str) -> &'a str {
    view.field(key).map_or("", |f| row.cells[f].text.as_str())
}

impl Shell {
    pub(super) fn career_people(&mut self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let words = names::terms(self.save_editor.search.read(cx).value().trim());
        let Some(open) = self.save_editor.open.as_ref() else {
            return div().into_any_element();
        };
        let (Some(view), Some(section)) = (open.view.as_ref(), open.section()) else {
            return div().into_any_element();
        };
        let shown: Vec<usize> = view
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r.matches(&words))
            .map(|(i, _)| i)
            .collect();
        let bar = self.career_section_bar(shown.len(), view.rows.len(), p, cx);
        if shown.is_empty() {
            return v_flex()
                .size_full()
                .child(bar)
                .child(
                    EmptyState::new(IconName::Search, tr("Nobody matches"))
                        .body(tr("No one in this section has every word of the search.")),
                )
                .into_any_element();
        }
        let picked = open
            .person
            .and_then(|id| view.rows.iter().position(|r| r.id == id));
        let compare: Vec<usize> = open
            .compare
            .get(section)
            .map(|ids| {
                ids.iter()
                    .filter_map(|id| view.rows.iter().position(|r| r.id == *id))
                    .collect()
            })
            .unwrap_or_default();
        let panel_w = if picked.is_some() { PANEL_W + GAP } else { 0. };
        let width = self.layout.content_width - crate::ui::facet::FILTERS_W - 20. - panel_w - 4.;
        let columns = ((width + GAP) / (CARD_W + GAP)).floor().max(1.) as usize;
        let card_w = ((width - GAP * (columns - 1) as f32) / columns as f32).floor() - 1.;
        let groups = groups(view, &open.teams, &shown);
        let mut blocks: Vec<AnyElement> = Vec::new();
        if compare.len() >= 2 {
            blocks.push(self.career_compare_table(view, &compare, p, cx));
        }
        for (group, rows) in groups {
            let team = match &group {
                Group::Team(t) => open.team(*t),
                _ => None,
            };
            let colour = team_colour(team, p.text_placeholder);
            let logo = match &group {
                Group::Team(t) => open.pictures.logos.get(t),
                _ => None,
            };
            let title = match (&group, team) {
                (Group::Team(_), Some(t)) => t.name.clone(),
                (Group::Team(t), None) => trf!("Team {id}", id = t),
                (Group::Free, _) => tr("Without a team").to_owned(),
                (Group::Retired, _) => tr("Retired").to_owned(),
            };
            let series = team.map(|t| match t.formula {
                1 => "F1",
                2 => "F2",
                3 => "F3",
                _ => "",
            });
            let cards: Vec<AnyElement> = rows
                .iter()
                .map(|&r| {
                    let row = &view.rows[r];
                    let mine = compare.contains(&r);
                    self.career_person_card(view, row, team, card_w, picked == Some(r), mine, p, cx)
                })
                .collect();
            let mut lines: Vec<AnyElement> = Vec::new();
            let mut cards = cards.into_iter().peekable();
            while cards.peek().is_some() {
                let chunk: Vec<AnyElement> = cards.by_ref().take(columns).collect();
                lines.push(
                    h_flex()
                        .gap(px(GAP))
                        .items_stretch()
                        .children(chunk)
                        .into_any_element(),
                );
            }
            blocks.push(
                v_flex()
                    .gap(px(GAP))
                    .child(
                        h_flex()
                            .gap(px(10.))
                            .items_center()
                            .child(div().w(px(4.)).h(px(18.)).rounded(px(2.)).bg(colour))
                            .children(logo.map(|l| img(l.clone()).size(px(22.)).flex_shrink_0()))
                            .child(
                                div()
                                    .text_size(font_px(14.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(title),
                            )
                            .children(series.filter(|s| !s.is_empty()).map(|s| tag(s, p)))
                            .when(team.is_some_and(|t| t.player), |d| {
                                d.child(tag(tr("Your team"), p))
                            })
                            .child(
                                div()
                                    .text_size(font_px(12.))
                                    .text_color(p.text_placeholder)
                                    .child(trn(rows.len(), "{count} person", "{count} people")),
                            ),
                    )
                    .children(lines)
                    .into_any_element(),
            );
        }
        let cards = self.save_editor.smooth.area(
            "career-people-scroll",
            v_flex()
                .id("career-people")
                .pb(px(24.))
                .gap(px(22.))
                .children(blocks),
            &self.save_editor.scroll,
            cx,
        );
        let panel = picked.map(|r| self.career_person_panel(view, r, p, cx));
        v_flex()
            .size_full()
            .child(bar)
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_start()
                    .gap(px(GAP))
                    .child(div().flex_1().min_w_0().h_full().flex().flex_col().child(cards))
                    .children(panel),
            )
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn career_person_card(
        &self,
        view: &View,
        row: &RowView,
        team: Option<&TeamInfo>,
        w: f32,
        open: bool,
        comparing: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colour = team_colour(team, p.accent);
        let id = row.id;
        let pictures = self.save_editor.open.as_ref().map(|o| &o.pictures);
        let face = pictures.and_then(|pi| pi.faces.get(&id));
        let flag = view
            .field("country")
            .and_then(|f| row.cells[f].value.int())
            .and_then(|c| pictures.and_then(|pi| pi.flags.get(&c)));
        let code = text_of(view, row, "code");
        let country = text_of(view, row, "country");
        let age = text_of(view, row, "age");
        let until = text_of(view, row, "until");
        let salary = text_of(view, row, "salary");
        let avg = average(view, row);
        let number = text_of(view, row, "number");
        let mut facts: Vec<String> = Vec::new();
        if !number.is_empty() {
            facts.push(format!("#{number}"));
        }
        if !age.is_empty() {
            facts.push(trf!("Age {age}", age = age));
        }
        if !until.is_empty() && team.is_some() {
            facts.push(trf!("Until {season}", season = until));
        }
        v_flex()
            .id(SharedString::from(format!("career-person-{id}")))
            .w(px(w))
            .p(px(12.))
            .gap(px(10.))
            .rounded(px(10.))
            .border_1()
            .bg(p.surface)
            .cursor_pointer()
            .map(|d| match open {
                true => d.border_color(colour),
                false => d
                    .border_color(p.border_variant)
                    .hover(move |s| s.border_color(p.border).bg(p.hover)),
            })
            .on_click(cx.listener(move |this, _, _, cx| this.career_pick(id, cx)))
            .child(
                h_flex()
                    .gap(px(10.))
                    .child(person_face(&row.label, face, colour, 42., p))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(font_px(14.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child(row.label.clone()),
                            )
                            .child(
                                h_flex()
                                    .gap(px(6.))
                                    .text_size(font_px(12.))
                                    .text_color(p.text_muted)
                                    .when(!code.is_empty(), |d| {
                                        d.child(
                                            div()
                                                .px(px(5.))
                                                .rounded(px(3.))
                                                .bg(colour.opacity(0.18))
                                                .text_color(p.text)
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(code.to_owned()),
                                        )
                                    })
                                    .children(flag.map(|f| img(f.clone()).size(px(16.)).flex_shrink_0()))
                                    .child(div().truncate().child(country.to_owned())),
                            ),
                    )
                    .children(avg.map(|a| {
                        v_flex()
                            .items_end()
                            .child(
                                div()
                                    .text_size(font_px(20.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rating_colour(a, p))
                                    .child(a.to_string()),
                            )
                            .child(
                                div()
                                    .text_size(font_px(10.))
                                    .text_color(p.text_placeholder)
                                    .child(tr("AVG")),
                            )
                    })),
            )
            .child(
                div()
                    .text_size(font_px(12.))
                    .text_color(p.text_muted)
                    .truncate()
                    .child(facts.join(" · ")),
            )
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(font_px(12.))
                            .text_color(p.text_muted)
                            .when(team.is_some(), |d| d.child(salary.to_owned())),
                    )
                    .child(
                        Button::new(SharedString::from(format!("career-compare-{id}")))
                            .ghost()
                            .tap_sm()
                            .compact()
                            .icon(if comparing {
                                IconName::SquareCheck
                            } else {
                                IconName::Square
                            })
                            .label(tr("Compare"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.career_compare(id, cx)
                            })),
                    ),
            )
            .into_any_element()
    }

    /// Every field of the picked person, to edit: profile, contract, status and ratings.
    fn career_person_panel(&self, view: &View, r: usize, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let row = &view.rows[r];
        let Some(open) = self.save_editor.open.as_ref() else {
            return div().into_any_element();
        };
        let team = view
            .field("team")
            .and_then(|f| row.cells[f].value.int())
            .and_then(|t| open.team(t));
        let colour = team_colour(team, p.accent);
        let group = |title: &'static str, keys: &[&str], cx: &mut Context<Self>| -> Option<AnyElement> {
            let rows: Vec<AnyElement> = keys
                .iter()
                .filter_map(|k| view.field(k))
                .map(|f| self.career_panel_field(view, r, f, p, cx))
                .collect();
            (!rows.is_empty()).then(|| {
                v_flex()
                    .gap(px(2.))
                    .child(label(title, p).pb(px(4.)))
                    .children(rows)
                    .into_any_element()
            })
        };
        let profile = group(tr("PROFILE"), &PROFILE, cx);
        let contract = group(tr("CONTRACT"), &CONTRACT, cx);
        let status = group(tr("STATUS"), &STATUS, cx);
        let stats: Vec<AnyElement> = ratings(view, row)
            .into_iter()
            .map(|(f, name, value)| self.career_rating_row(view, r, f, name, value, p, cx))
            .collect();
        let id = row.id;
        let section = open.section().unwrap_or_default();
        let ops = view.row_ops;
        let editable = self.save_editor.editable();
        let copy = (ops.add && ops.proven).then(|| {
            Button::new("career-panel-copy")
                .ghost()
                .tap_sm()
                .icon(IconName::Copy)
                .tooltip(tr("Add a copy of this person, without a team"))
                .disabled(!editable)
                .on_click(cx.listener(move |this, _, _, cx| this.career_add_row(section, Some(id), cx)))
        });
        let remove = (ops.remove && ops.proven).then(|| {
            Button::new("career-panel-remove")
                .ghost()
                .tap_sm()
                .icon(IconName::Trash)
                .tooltip(tr(
                    "Take this person away: only someone with no contract and no record in the game",
                ))
                .disabled(!editable)
                .on_click(cx.listener(move |this, _, _, cx| this.career_remove_row(section, id, cx)))
        });
        let face = self.career_face_rows(row.id, p, cx);
        let head = h_flex()
            .gap(px(12.))
            .child(person_face(
                &row.label,
                open.pictures.faces.get(&row.id),
                colour,
                if face.is_some() { 96. } else { 56. },
                p,
            ))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(font_px(17.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(row.label.clone()),
                    )
                    .child(
                        div()
                            .text_size(font_px(13.))
                            .text_color(p.text_muted)
                            .child(team.map_or_else(|| tr("Without a team").to_owned(), |t| t.name.clone())),
                    ),
            )
            .children(copy)
            .children(remove)
            .child(
                Button::new("career-panel-close")
                    .ghost()
                    .tap_sm()
                    .icon(IconName::X)
                    .on_click(cx.listener(move |this, _, _, cx| this.career_pick(id, cx))),
            );
        v_flex()
            .w(px(PANEL_W))
            .flex_shrink_0()
            .h_full()
            .rounded(px(10.))
            .border_1()
            .border_color(p.border_variant)
            .bg(p.surface)
            .overflow_hidden()
            .child(div().h(px(4.)).w_full().bg(colour))
            .child(
                v_flex()
                    .id("career-panel")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(px(16.))
                    .gap(px(18.))
                    .child(head)
                    .children(face)
                    .children(profile)
                    .children(contract)
                    .children(status)
                    .when(!stats.is_empty(), |d| {
                        d.child(
                            v_flex()
                                .gap(px(2.))
                                .child(label(tr("RATINGS"), p).pb(px(4.)))
                                .children(stats),
                        )
                    }),
            )
            .into_any_element()
    }

    pub(super) fn career_panel_field(
        &self,
        view: &View,
        r: usize,
        f: usize,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let row = &view.rows[r];
        let field = &view.fields[f];
        let cell = &row.cells[f];
        let section = self
            .save_editor
            .open
            .as_ref()
            .and_then(|o| o.section())
            .unwrap_or_default();
        let at = cell
            .target
            .as_ref()
            .filter(|_| field.proven)
            .map(|_| EditAt::Field {
                section,
                row: row.id,
                field: field.key.clone(),
            });
        let choices = view.choices(r, f).is_some().then_some((r, f));
        let id = SharedString::from(format!("career-panel-{}-{}", row.id, field.key));
        h_flex()
            .h(px(34.))
            .gap(px(12.))
            .border_b_1()
            .border_color(p.border_variant)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(font_px(13.))
                    .text_color(p.text_muted)
                    .child(field.label.clone()),
            )
            .child(self.career_cell(id, at, field.kind, &cell.text, choices, FIELD_W, p, cx))
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn career_rating_row(
        &self,
        view: &View,
        r: usize,
        f: usize,
        name: &str,
        value: Option<i64>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let row = &view.rows[r];
        let field = &view.fields[f];
        let cell = &row.cells[f];
        let section = self
            .save_editor
            .open
            .as_ref()
            .and_then(|o| o.section())
            .unwrap_or_default();
        let at = cell
            .target
            .as_ref()
            .filter(|_| field.proven)
            .map(|_| EditAt::Field {
                section,
                row: row.id,
                field: field.key.clone(),
            });
        let v = value.unwrap_or(0).clamp(0, 100);
        let colour = rating_colour(v, p);
        let id = SharedString::from(format!("career-rating-{}-{}", row.id, field.key));
        h_flex()
            .h(px(32.))
            .gap(px(10.))
            .child(
                div()
                    .w(px(150.))
                    .flex_shrink_0()
                    .truncate()
                    .text_size(font_px(13.))
                    .text_color(p.text_muted)
                    .child(name.to_owned()),
            )
            .child(
                div()
                    .flex_1()
                    .h(px(6.))
                    .rounded(px(3.))
                    .bg(p.border_variant)
                    .child(
                        div()
                            .h_full()
                            .rounded(px(3.))
                            .bg(colour)
                            .w(relative(v as f32 / 100.)),
                    ),
            )
            .child(self.career_cell(id, at, field.kind, &cell.text, None, 56., p, cx))
            .into_any_element()
    }

    /// The people picked to compare, side by side: each rating with the best of them marked.
    fn career_compare_table(
        &self,
        view: &View,
        picked: &[usize],
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(open) = self.save_editor.open.as_ref() else {
            return div().into_any_element();
        };
        let team_of = |r: usize| {
            view.field("team")
                .and_then(|f| view.rows[r].cells[f].value.int())
                .and_then(|t| open.team(t))
        };
        let first = &view.rows[picked[0]];
        let stats = ratings(view, first);
        let swap = match (open.section(), picked) {
            (Some(section), &[a, b]) => {
                let seated = (team_of(a).is_some(), team_of(b).is_some());
                let offered = match seated {
                    (true, true) => section == "drivers" || view.row_ops.proven,
                    (true, false) | (false, true) => view.row_ops.proven,
                    (false, false) => false,
                };
                let label = match seated {
                    (true, true) => tr("Swap seats"),
                    _ => tr("Take the seat"),
                };
                offered.then(|| (view.rows[a].id, view.rows[b].id, label))
            }
            _ => None,
        };
        let col_w = 150.;
        let heads = picked.iter().map(|&r| {
            let row = &view.rows[r];
            let colour = team_colour(team_of(r), p.accent);
            h_flex()
                .w(px(col_w))
                .flex_shrink_0()
                .gap(px(8.))
                .child(person_face(
                    &row.label,
                    open.pictures.faces.get(&row.id),
                    colour,
                    26.,
                    p,
                ))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(font_px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(row.label.clone()),
                )
        });
        let mut lines: Vec<AnyElement> = Vec::new();
        let mut rows_of = |name: String, values: Vec<Option<i64>>| {
            let best = values.iter().flatten().max().copied();
            lines.push(
                h_flex()
                    .h(px(30.))
                    .border_t_1()
                    .border_color(p.border_variant)
                    .child(
                        div()
                            .w(px(170.))
                            .flex_shrink_0()
                            .text_size(font_px(13.))
                            .text_color(p.text_muted)
                            .truncate()
                            .child(name),
                    )
                    .children(values.into_iter().map(|v| {
                        let top = v.is_some() && v == best && best.is_some();
                        let n = v.unwrap_or(0).clamp(0, 100);
                        h_flex()
                            .w(px(col_w))
                            .flex_shrink_0()
                            .gap(px(8.))
                            .pr(px(12.))
                            .child(
                                div()
                                    .flex_1()
                                    .h(px(5.))
                                    .rounded(px(3.))
                                    .bg(p.border_variant)
                                    .child(
                                        div()
                                            .h_full()
                                            .rounded(px(3.))
                                            .bg(if top { p.success } else { p.text_placeholder })
                                            .w(relative(n as f32 / 100.)),
                                    ),
                            )
                            .child(
                                div()
                                    .w(px(26.))
                                    .text_size(font_px(13.))
                                    .when(top, |d| d.font_weight(FontWeight::SEMIBOLD).text_color(p.success))
                                    .child(v.map_or_else(|| "—".to_owned(), |n| n.to_string())),
                            )
                    }))
                    .into_any_element(),
            );
        };
        rows_of(
            tr("Average").to_owned(),
            picked.iter().map(|&r| average(view, &view.rows[r])).collect(),
        );
        for (f, name, _) in &stats {
            rows_of(
                (*name).to_owned(),
                picked
                    .iter()
                    .map(|&r| view.rows[r].cells[*f].value.int())
                    .collect(),
            );
        }
        for key in ["mentality", "marketability", "aggression", "improvability"] {
            if let Some(f) = view.field(key) {
                rows_of(
                    view.fields[f].label.clone(),
                    picked
                        .iter()
                        .map(|&r| match &view.rows[r].cells[f].value {
                            Cell::Int(n) => Some(*n),
                            _ => None,
                        })
                        .collect(),
                );
            }
        }
        v_flex()
            .p(px(14.))
            .gap(px(10.))
            .rounded(px(10.))
            .border_1()
            .border_color(p.border_variant)
            .bg(p.surface)
            .child(
                h_flex()
                    .gap(px(10.))
                    .child(
                        Icon::new(IconName::GitCompareArrows)
                            .size(px(15.))
                            .text_color(p.tab_editor),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_size(font_px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(tr("Side by side")),
                    )
                    .children(swap.map(|(a, b, label)| {
                        Button::new("career-compare-swap")
                            .ghost()
                            .tap_sm()
                            .icon(IconName::ArrowLeftRight)
                            .label(label)
                            .disabled(!self.save_editor.editable())
                            .when_some(self.save_editor.why_not(), |b, why| b.tooltip(why))
                            .on_click(cx.listener(move |this, _, _, cx| this.career_swap(a, b, cx)))
                    }))
                    .child(
                        Button::new("career-compare-clear")
                            .ghost()
                            .tap_sm()
                            .icon(IconName::X)
                            .label(tr("Clear"))
                            .on_click(cx.listener(|this, _, _, cx| this.career_clear_compare(cx))),
                    ),
            )
            .child(h_flex().child(div().w(px(170.)).flex_shrink_0()).children(heads))
            .children(lines)
            .into_any_element()
    }
}

/// A person's round face: their picture from the game's files on their team's colour, else their initials on it.
pub(crate) fn person_face(
    name: &str,
    image: Option<&Arc<Image>>,
    colour: Hsla,
    size: f32,
    p: Palette,
) -> Div {
    let face = div()
        .size(px(size))
        .flex_shrink_0()
        .rounded_full()
        .overflow_hidden()
        .border_1()
        .border_color(colour);
    match image {
        Some(image) => face.bg(colour.opacity(0.3)).child(img(image.clone()).size_full()),
        None => face
            .flex()
            .items_center()
            .justify_center()
            .bg(colour.opacity(0.85))
            .text_color(p.on_accent)
            .text_size(font_px(size * 0.38))
            .font_weight(FontWeight::SEMIBOLD)
            .child(initials(name)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    use swofty_core::games::f1_manager_24::career::{CellView, FieldView, Kind, RowOps};

    fn field(key: &str, kind: Kind) -> FieldView {
        FieldView {
            key: key.into(),
            label: key.into(),
            kind,
            editable: true,
            proven: true,
            choices: None,
        }
    }

    fn cell(value: Cell) -> CellView {
        CellView {
            text: value.text(),
            value,
            target: None,
            choices: None,
        }
    }

    fn person(id: i64, team: Option<i64>, retired: bool, stats: [i64; 2]) -> RowView {
        RowView {
            id,
            label: format!("Person {id}"),
            cells: vec![
                cell(team.map_or(Cell::Null, Cell::Int)),
                cell(Cell::Int(i64::from(retired))),
                cell(Cell::Int(stats[0])),
                cell(Cell::Int(stats[1])),
            ],
        }
    }

    fn team(id: i64, formula: i64) -> TeamInfo {
        TeamInfo {
            id,
            name: format!("Team {id}"),
            formula,
            colour: None,
            player: false,
        }
    }

    fn view() -> View {
        View {
            id: "drivers".into(),
            title: "Drivers".into(),
            fields: vec![
                field("team", Kind::Choice),
                field("retired", Kind::Bool),
                field("stat2", Kind::Int),
                field("stat3", Kind::Int),
            ],
            rows: vec![
                person(1, Some(2), false, [90, 80]),
                person(2, None, false, [50, 60]),
                person(3, Some(1), false, [70, 71]),
                person(4, Some(1), true, [40, 40]),
                person(5, Some(9), false, [60, 60]),
            ],
            row_ops: RowOps::default(),
            children: Vec::new(),
        }
    }

    #[test]
    fn people_group_by_team_in_the_games_order_then_free_then_retired() {
        let v = view();
        let teams = [team(1, 1), team(2, 1)];
        let all: Vec<usize> = (0..v.rows.len()).collect();
        let g = groups(&v, &teams, &all);
        let order: Vec<(Group, Vec<usize>)> = vec![
            (Group::Team(1), vec![2]),
            (Group::Team(2), vec![0]),
            (Group::Team(9), vec![4]),
            (Group::Free, vec![1]),
            (Group::Retired, vec![3]),
        ];
        assert_eq!(g, order);
        let some = groups(&v, &teams, &[0, 1]);
        assert_eq!(some, vec![(Group::Team(2), vec![0]), (Group::Free, vec![1])]);
    }

    #[test]
    fn the_average_takes_every_rating() {
        let v = view();
        assert_eq!(average(&v, &v.rows[0]), Some(85));
        assert_eq!(average(&v, &v.rows[2]), Some(71));
        assert_eq!(ratings(&v, &v.rows[0]).len(), 2);
    }
}
