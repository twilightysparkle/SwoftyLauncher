//! The DB Editor's tables: a section as one row per record, the list of the database's tables, and a table's rows,
//! with every cell that can change edited in place: typed, picked from a list, or switched.

use std::ops::Range;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::Input;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::{Disableable, Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::games::f1_manager_24::career::{Cell, Kind, names, sections};
use swofty_i18n::{tr, trf, trn};

use super::page::section_title;
use super::{BULK_PROVEN, EditAt, Layout, Place, TABLE_PAGE};
use crate::shell::Shell;
use crate::ui::scale::{Hit, font_px, px};
use crate::ui::theme::{Palette, palette, scrollbar_x};
use crate::ui::{EmptyState, Segmented};

const LABEL_W: f32 = 210.;
const HEADER_H: f32 = 32.;
const ROW_H: f32 = 36.;
const RAW_W: f32 = 150.;
const ROWID_W: f32 = 80.;

/// A section's own note under its title: what can't change there and why.
fn section_note(id: &str) -> Option<&'static str> {
    match id {
        "calendar" => Some(tr(
            "Finished races can't be changed. Dates, tracks and formats are fixed once the season's first race starts; the weather can change for any race not run yet.",
        )),
        "car" => Some(tr(
            "The bars compare every team's score out of 100 for each stat of a part. Figure is the stat in the game's own unit and Score its value out of 1000; changing the figure moves the score with it.",
        )),
        "teams" => Some(tr(
            "Changing a customer team's engine fits that supplier's engine, ERS and gearbox to its car. Works teams keep their own.",
        )),
        "pitcrew" => Some(tr("Each stat is out of 100.")),
        "history" => Some(tr(
            "What each team won before the career started. The game adds what it wins in the career on top.",
        )),
        "ai" => Some(tr(
            "Every AI team works down this list from the top: hiring staff, developing parts and upgrading buildings to the goals set here. A step that waits holds the list until the steps above it are done.",
        )),
        "engineers" => Some(tr(
            "The game shows these stats with its own bonuses on top, so one can show a few points higher there: a Composure of 90 here showed as 96 in game.",
        )),
        "results" => Some(tr(
            "The season's drivers by their place in the championship, and where each finished every race run so far.",
        )),
        "constructors" | "records" => Some(tr(
            "The game writes these as races are run, so they can't be changed here.",
        )),
        "facilities" => Some(tr("Condition is how worn a building is; 100% is new.")),
        "regulations" => Some(tr("A rule takes values between its lowest and highest.")),
        _ => None,
    }
}

impl Shell {
    /// The bar over a section: its title, how many rows show, and Cards or Table for people.
    pub(super) fn career_section_bar(
        &self,
        shown: usize,
        total: usize,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let Some(open) = self.save_editor.open.as_ref() else {
            return div();
        };
        let id = open.section().unwrap_or_default();
        let season = self.save_editor.season();
        let count = match shown == total {
            true if season => trn(total, "{count} round", "{count} rounds"),
            true => trn(total, "{count} row", "{count} rows"),
            false => trf!("{shown} of {total}", shown = shown, total = total),
        };
        let ops = open.view.as_ref().map(|v| v.row_ops).unwrap_or_default();
        let add = (ops.add && ops.proven).then(|| {
            let label = match open.people() {
                true => tr("New person"),
                false => tr("Add row"),
            };
            Button::new("career-add-row")
                .ghost()
                .tap_sm()
                .icon(IconName::Plus)
                .label(label)
                .disabled(!self.save_editor.editable())
                .when_some(self.save_editor.why_not(), |b, why| b.tooltip(why))
                .on_click(cx.listener(move |this, _, _, cx| this.career_add_row(id, None, cx)))
        });
        let fields: Vec<(String, String)> = open
            .view
            .as_ref()
            .map(|v| {
                v.fields
                    .iter()
                    .filter(|f| f.editable && f.proven)
                    .map(|f| (f.key.clone(), f.label.clone()))
                    .collect()
            })
            .unwrap_or_default();
        let why = self.save_editor.why_not();
        let set = (BULK_PROVEN && !fields.is_empty() && shown > 1 && !season).then(|| {
            let shell = cx.entity().downgrade();
            Button::new("career-bulk")
                .ghost()
                .tap_sm()
                .icon(IconName::ListChecks)
                .label(trn(
                    shown,
                    "Set a field on {count} row",
                    "Set a field on {count} rows",
                ))
                .dropdown_caret(true)
                .disabled(!self.save_editor.editable())
                .when_some(why, |b, why| b.tooltip(why))
                .dropdown_menu_with_anchor(Anchor::TopRight, move |mut menu, _, _| {
                    for (key, label) in &fields {
                        let (shell, key) = (shell.clone(), key.clone());
                        menu = menu.item(PopupMenuItem::new(label.clone()).on_click(move |_, window, cx| {
                            shell
                                .update(cx, |this, cx| this.career_bulk_start(key.clone(), window, cx))
                                .ok();
                        }));
                    }
                    menu
                })
        });
        let bulk = self.save_editor.bulk.as_ref().map(|b| {
            let label = open
                .view
                .as_ref()
                .and_then(|v| v.field(&b.field).map(|i| v.fields[i].label.clone()))
                .unwrap_or_default();
            h_flex()
                .gap(px(8.))
                .items_center()
                .child(
                    div()
                        .text_size(font_px(13.))
                        .text_color(p.text_muted)
                        .child(trf!("{field} for every row shown:", field = label)),
                )
                .child(div().w(px(220.)).child(Input::new(&b.input).tap_sm()))
                .child(
                    Button::new("career-bulk-set")
                        .primary()
                        .tap_sm()
                        .label(trn(shown, "Set {count} row", "Set {count} rows"))
                        .disabled(!self.save_editor.editable())
                        .on_click(cx.listener(|this, _, _, cx| this.career_bulk_set(cx))),
                )
                .child(
                    Button::new("career-bulk-cancel")
                        .ghost()
                        .tap_sm()
                        .label(tr("Cancel"))
                        .on_click(cx.listener(|this, _, _, cx| this.career_bulk_cancel(cx))),
                )
        });
        let calendar = (id == "calendar" && super::swap::shown()).then(|| {
            let shell = cx.entity().downgrade();
            let table = shell.clone();
            Segmented::new("career-calendar-view", p)
                .item(tr("Season"), !open.swap.table, move |_, cx| {
                    shell
                        .update(cx, |this, cx| this.career_season_table(false, cx))
                        .ok();
                })
                .item(tr("Table view"), open.swap.table, move |_, cx| {
                    table
                        .update(cx, |this, cx| this.career_season_table(true, cx))
                        .ok();
                })
        });
        let toggle = open.people().then(|| {
            let shell = cx.entity().downgrade();
            let cards = shell.clone();
            Segmented::new("career-layout", p)
                .item(tr("Cards"), open.layout == Layout::Cards, move |_, cx| {
                    cards
                        .update(cx, |this, cx| this.career_layout(Layout::Cards, cx))
                        .ok();
                })
                .item(tr("Table"), open.layout == Layout::Table, move |_, cx| {
                    shell
                        .update(cx, |this, cx| this.career_layout(Layout::Table, cx))
                        .ok();
                })
        });
        v_flex()
            .flex_shrink_0()
            .pb(px(12.))
            .gap(px(4.))
            .child(
                h_flex()
                    .gap(px(12.))
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(font_px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(section_title(id)),
                    )
                    .child(
                        div()
                            .text_size(font_px(12.))
                            .text_color(p.text_placeholder)
                            .child(count),
                    )
                    .children(set)
                    .children(add)
                    .children(toggle)
                    .children(calendar),
            )
            .children(bulk)
            .children(
                section_note(id).map(|n| div().text_size(font_px(12.)).text_color(p.text_muted).child(n)),
            )
    }

    /// A section as a table, filtered by the search.
    pub(super) fn career_section(&mut self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        if self.save_editor.season() {
            return self.career_season(p, cx);
        }
        let words = names::terms(self.save_editor.search.read(cx).value().trim());
        let Some(view) = self.save_editor.open.as_ref().and_then(|o| o.view.as_ref()) else {
            return div().into_any_element();
        };
        let shown: Vec<usize> = view
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r.matches(&words))
            .map(|(i, _)| i)
            .collect();
        let total = view.rows.len();
        let section = view.id.as_str();
        let widths: Vec<f32> = view
            .fields
            .iter()
            .map(|f| super::car::width(section, &f.key, f.kind))
            .collect();
        let labels: Vec<String> = view.fields.iter().map(|f| f.label.clone()).collect();
        let bar = self.career_section_bar(shown.len(), total, p, cx);
        if shown.is_empty() {
            return v_flex()
                .size_full()
                .child(bar)
                .child(
                    EmptyState::new(IconName::Search, tr("Nothing matches"))
                        .body(tr("No row of this section has every word of the search.")),
                )
                .into_any_element();
        }
        let shown = Rc::new(shown);
        let rows = shown.clone();
        let header_cells = labels.iter().zip(&widths).map(|(l, w)| {
            div()
                .w(px(*w))
                .flex_shrink_0()
                .pr(px(10.))
                .truncate()
                .child(l.clone())
        });
        let grid = self.career_grid(
            "career-section",
            header_cells.map(IntoElement::into_any_element).collect(),
            widths.iter().sum::<f32>(),
            (tr("Name"), LABEL_W),
            shown.len(),
            cx.processor(move |this, range: Range<usize>, _, cx| this.career_section_rows(&rows, range, cx)),
            p,
            cx,
        );
        let chart = self.career_car_chart(p, cx);
        v_flex()
            .size_full()
            .child(bar)
            .children(chart)
            .child(grid)
            .into_any_element()
    }

    /// A section of one record, the career, as label and value rows rather than a table of one row.
    pub(super) fn career_sheet(&mut self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(view) = self.save_editor.open.as_ref().and_then(|o| o.view.as_ref()) else {
            return div().into_any_element();
        };
        if view.rows.len() != 1 {
            return self.career_section(p, cx);
        }
        let fields: Vec<AnyElement> = (0..view.fields.len())
            .map(|f| self.career_panel_field(view, 0, f, p, cx))
            .collect();
        v_flex()
            .size_full()
            .child(self.career_section_bar(1, 1, p, cx))
            .child(
                v_flex()
                    .id("career-sheet")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(v_flex().w(px(520.)).children(fields)),
            )
            .into_any_element()
    }

    /// A table with a header, rows drawn as they scroll into view, and a sideways scroll for wide ones.
    #[allow(clippy::too_many_arguments)]
    fn career_grid<R>(
        &self,
        id: &'static str,
        header: Vec<AnyElement>,
        columns: f32,
        first: (&'static str, f32),
        count: usize,
        rows: R,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement
    where
        R: 'static + Fn(Range<usize>, &mut Window, &mut App) -> Vec<AnyElement>,
    {
        let width = first.1 + columns + 24.;
        let header = h_flex()
            .h(px(HEADER_H))
            .px(px(12.))
            .flex_shrink_0()
            .border_b_1()
            .border_color(p.border_variant)
            .text_size(font_px(11.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(p.text_placeholder)
            .child(div().w(px(first.1)).flex_shrink_0().child(first.0))
            .children(header);
        let list = uniform_list(id, count, rows)
            .flex_1()
            .track_scroll(&self.save_editor.rows_scroll);
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .rounded(px(6.))
            .border_1()
            .border_color(p.border_variant)
            .overflow_hidden()
            .child(
                div()
                    .id(SharedString::from(format!("{id}-scroll")))
                    .size_full()
                    .flex()
                    .overflow_x_scroll()
                    .restrict_scroll_to_axis()
                    .track_scroll(&self.save_editor.grid_scroll)
                    .child(
                        v_flex()
                            .flex_none()
                            .w(px(width))
                            .h_full()
                            .child(header)
                            .child(list),
                    ),
            )
            .child(
                div().absolute().inset_0().child(
                    scrollbar_x(&self.save_editor.grid_scroll)
                        .id(SharedString::from(format!("{id}-scrollbar")))
                        .viewport_from_layout(),
                ),
            )
            .child(
                div()
                    .absolute()
                    .top(px(HEADER_H))
                    .bottom_0()
                    .left_0()
                    .right_0()
                    .child(
                        self.save_editor
                            .rows_motion
                            .overlay(&self.save_editor.rows_scroll, cx),
                    ),
            )
            .into_any_element()
    }

    fn career_section_rows(
        &mut self,
        shown: &[usize],
        range: Range<usize>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let p = palette(cx);
        let Some(open) = self.save_editor.open.as_ref() else {
            return Vec::new();
        };
        let (Some(view), Some(section)) = (open.view.as_ref(), open.section()) else {
            return Vec::new();
        };
        let mut out = Vec::with_capacity(range.len());
        for i in range {
            let Some(&r) = shown.get(i) else {
                continue;
            };
            let row = &view.rows[r];
            let picture = match section {
                "teams" | "pitcrew" | "constructors" => open.pictures.logos.get(&row.id).map(|l| (l, false)),
                "results" | "records" => open.pictures.faces.get(&row.id).map(|f| (f, true)),
                _ => None,
            };
            let first_of_part = section == "car" && {
                let part = sections::part_rows(view, r);
                i == 0 || !part.contains(&shown[i - 1])
            };
            let cells: Vec<AnyElement> = view
                .fields
                .iter()
                .enumerate()
                .map(|(f, field)| {
                    let cell = &row.cells[f];
                    let at = cell
                        .target
                        .as_ref()
                        .filter(|_| field.proven)
                        .map(|_| EditAt::Field {
                            section,
                            row: row.id,
                            field: field.key.clone(),
                        });
                    let id = SharedString::from(format!("career-cell-{section}-{}-{}", row.id, field.key));
                    let choices =
                        (field.kind == Kind::Choice && view.choices(r, f).is_some()).then_some((r, f));
                    let stepper = match (section, field.key.as_str()) {
                        ("car", "value") => at.is_some().then_some((false, true)),
                        ("car", "part") => Some((true, first_of_part)),
                        _ => None,
                    };
                    let room = stepper.map_or(0., |_| super::car::buttons_width());
                    let drawn = self.career_cell(
                        id,
                        at,
                        field.kind,
                        &cell.text,
                        choices,
                        super::car::width(section, &field.key, field.kind) - room,
                        p,
                        cx,
                    );
                    match stepper {
                        Some((whole_part, buttons)) => {
                            self.career_step_cell(view, r, whole_part, buttons, drawn, cx)
                        }
                        None => drawn,
                    }
                })
                .collect();
            out.push(
                h_flex()
                    .id(SharedString::from(format!("career-row-{section}-{}", row.id)))
                    .w_full()
                    .h(px(ROW_H))
                    .px(px(12.))
                    .when(i > 0, |d| d.border_t_1().border_color(p.border_variant))
                    .hover(move |s| s.bg(p.hover))
                    .child(
                        h_flex()
                            .w(px(LABEL_W))
                            .flex_shrink_0()
                            .pr(px(10.))
                            .gap(px(8.))
                            .items_center()
                            .children(picture.map(|(image, round)| {
                                img(image.clone())
                                    .size(px(20.))
                                    .flex_shrink_0()
                                    .when(round, |i| i.rounded_full())
                            }))
                            .child(
                                div()
                                    .min_w_0()
                                    .text_size(font_px(13.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .truncate()
                                    .child(row.label.clone()),
                            ),
                    )
                    .children(cells)
                    .into_any_element(),
            );
        }
        out
    }

    /// One cell of a table: the box being typed into, a list to pick from, a switch, or text to click and type.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn career_cell(
        &self,
        id: SharedString,
        at: Option<EditAt>,
        kind: Kind,
        text: &str,
        choices: Option<(usize, usize)>,
        width: f32,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let editable = self.save_editor.editable();
        let base = div()
            .w(px(width))
            .flex_shrink_0()
            .h_full()
            .flex()
            .items_center()
            .pr(px(10.));
        let Some(at) = at.filter(|_| editable) else {
            return match text.is_empty() {
                true => base
                    .text_size(font_px(13.))
                    .text_color(p.text_placeholder)
                    .child("—"),
                false => base
                    .text_size(font_px(13.))
                    .text_color(p.text_muted)
                    .child(div().truncate().child(text.to_owned())),
            }
            .into_any_element();
        };
        if let Some(cell) = self.save_editor.cell.as_ref().filter(|c| c.at == at) {
            return base.child(Input::new(&cell.input).tap_sm()).into_any_element();
        }
        if let Some((row, field)) = choices {
            let shell = cx.entity().downgrade();
            let current = text.to_owned();
            return base
                .child(
                    div().ml(px(-5.)).child(
                        Button::new(id)
                            .ghost()
                            .tap_sm()
                            .compact()
                            .label(if text.is_empty() {
                                "—".to_owned()
                            } else {
                                text.to_owned()
                            })
                            .dropdown_caret(true)
                            .dropdown_menu_with_anchor(Anchor::TopLeft, move |mut menu, _, cx| {
                                let Some(this) = shell.upgrade() else {
                                    return menu;
                                };
                                let choices: Vec<(i64, String)> = this
                                    .read(cx)
                                    .save_editor
                                    .open
                                    .as_ref()
                                    .and_then(|o| o.view.as_ref())
                                    .and_then(|v| v.choices(row, field))
                                    .map(<[_]>::to_vec)
                                    .unwrap_or_default();
                                menu = menu.scrollable(true).max_h(px(360.));
                                for (value, label) in choices {
                                    let shell = shell.clone();
                                    let at = at.clone();
                                    menu = menu.item(
                                        PopupMenuItem::new(label.clone())
                                            .checked(label == current)
                                            .on_click(move |_, _, cx| {
                                                shell
                                                    .update(cx, |this, cx| {
                                                        this.career_edit(at.clone(), value.to_string(), cx)
                                                    })
                                                    .ok();
                                            }),
                                    );
                                }
                                menu
                            }),
                    ),
                )
                .into_any_element();
        }
        if kind == Kind::Bool {
            let on = text == "Yes";
            return base
                .child(crate::ui::Toggle::new(id, on).on_change({
                    let shell = cx.entity().downgrade();
                    move |on, _, cx| {
                        let value = if *on { "1" } else { "0" };
                        shell
                            .update(cx, |this, cx| this.career_edit(at.clone(), value.to_owned(), cx))
                            .ok();
                    }
                }))
                .into_any_element();
        }
        let shown = text.to_owned();
        base.id(id)
            .cursor_pointer()
            .rounded(px(4.))
            .text_size(font_px(13.))
            .hover(move |s| s.bg(p.elevated))
            .child(div().truncate().child(if text.is_empty() {
                "—".to_owned()
            } else {
                text.to_owned()
            }))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.career_start_cell(at.clone(), shown.clone(), window, cx)
            }))
            .into_any_element()
    }

    /// Every table of the database with its row count, filtered by the search.
    pub(super) fn career_tables(&mut self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let words = names::terms(self.save_editor.search.read(cx).value().trim());
        let Some(open) = self.save_editor.open.as_ref() else {
            return div().into_any_element();
        };
        let tables: Vec<(String, i64)> = open
            .tables
            .iter()
            .filter(|t| {
                let name = t.name.to_lowercase();
                words.iter().all(|w| name.contains(w.as_str()))
            })
            .map(|t| (t.name.clone(), t.rows))
            .collect();
        let total = open.tables.len();
        let bar = v_flex()
            .flex_shrink_0()
            .pb(px(12.))
            .gap(px(4.))
            .child(
                h_flex()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex_1()
                            .text_size(font_px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(tr("All tables")),
                    )
                    .child(
                        div()
                            .text_size(font_px(12.))
                            .text_color(p.text_placeholder)
                            .child(trn(total, "{count} table", "{count} tables")),
                    ),
            )
            .child(div().text_size(font_px(12.)).text_color(p.text_muted).child(tr(
                "Every table of the career's database as the game keeps it. Keys other rows point at stay as they are.",
            )))
            .child(
                h_flex()
                    .gap(px(6.))
                    .text_size(font_px(12.))
                    .text_color(p.warning)
                    .child(Icon::new(IconName::TriangleAlert).size(px(13.)))
                    .child(tr(
                        "Not proven in game: an edit here may be undone or stop the game. The sections hold the edits a test run showed the game takes.",
                    )),
            );
        let tables = Rc::new(tables);
        let list_rows = tables.clone();
        let list = uniform_list(
            "career-tables",
            tables.len(),
            cx.processor(move |_, range: Range<usize>, _, cx| {
                let p = palette(cx);
                range
                    .filter_map(|i| list_rows.get(i).map(|t| (i, t.clone())))
                    .map(|(i, (name, rows))| {
                        let to = name.clone();
                        h_flex()
                            .id(SharedString::from(format!("career-table-{name}")))
                            .w_full()
                            .h(px(ROW_H))
                            .px(px(12.))
                            .gap(px(10.))
                            .cursor_pointer()
                            .when(i > 0, |d| d.border_t_1().border_color(p.border_variant))
                            .hover(move |s| s.bg(p.hover))
                            .child(
                                Icon::new(IconName::Table2)
                                    .size(px(14.))
                                    .text_color(p.text_placeholder),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(font_px(13.))
                                    .child(name),
                            )
                            .child(
                                div()
                                    .text_size(font_px(12.))
                                    .text_color(p.text_placeholder)
                                    .child(trn(rows as usize, "{count} row", "{count} rows")),
                            )
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.career_go(Place::Table(to.clone()), window, cx)
                            }))
                            .into_any_element()
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .flex_1()
        .track_scroll(&self.save_editor.rows_scroll);
        v_flex()
            .size_full()
            .child(bar)
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(p.border_variant)
                    .overflow_hidden()
                    .child(
                        self.save_editor
                            .rows_motion
                            .wrap(list, &self.save_editor.rows_scroll, cx),
                    ),
            )
            .into_any_element()
    }

    /// A page of one table's rows, searched in the database, every cell but keys and binary data editable.
    pub(super) fn career_table(&mut self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(open) = self.save_editor.open.as_ref() else {
            return div().into_any_element();
        };
        let Some(page) = open.page.as_ref() else {
            return div().into_any_element();
        };
        let (offset, total, shown) = (open.offset, page.total, page.rows.len() as i64);
        let from = if shown == 0 { 0 } else { offset + 1 };
        let back = Button::new("career-table-back")
            .ghost()
            .tap_sm()
            .icon(IconName::ArrowLeft)
            .label(tr("All tables"))
            .on_click(cx.listener(|this, _, window, cx| this.career_go(Place::Tables, window, cx)));
        let pager = h_flex()
            .gap(px(6.))
            .child(
                div()
                    .text_size(font_px(12.))
                    .text_color(p.text_placeholder)
                    .child(trf!(
                        "{from}–{to} of {total}",
                        from = from,
                        to = offset + shown,
                        total = total
                    )),
            )
            .child(
                Button::new("career-table-prev")
                    .ghost()
                    .tap_sm()
                    .icon(IconName::ChevronLeft)
                    .disabled(offset == 0)
                    .on_click(cx.listener(move |this, _, _, cx| this.career_page(offset - TABLE_PAGE, cx))),
            )
            .child(
                Button::new("career-table-next")
                    .ghost()
                    .tap_sm()
                    .icon(IconName::ChevronRight)
                    .disabled(offset + shown >= total)
                    .on_click(cx.listener(move |this, _, _, cx| this.career_page(offset + TABLE_PAGE, cx))),
            );
        let bar = h_flex()
            .flex_shrink_0()
            .pb(px(12.))
            .gap(px(12.))
            .child(back)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(font_px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(page.table.clone()),
            )
            .child(pager);
        if page.rows.is_empty() {
            return v_flex()
                .size_full()
                .child(bar)
                .child(
                    EmptyState::new(IconName::Table2, tr("No rows"))
                        .body(tr("This table has no rows, or none with the search's text.")),
                )
                .into_any_element();
        }
        let header: Vec<AnyElement> = page
            .columns
            .iter()
            .map(|c| {
                h_flex()
                    .w(px(RAW_W))
                    .flex_shrink_0()
                    .pr(px(10.))
                    .gap(px(4.))
                    .child(div().truncate().child(c.name.clone()))
                    .when(c.key, |d| {
                        d.child(
                            Icon::new(IconName::KeyRound)
                                .size(px(11.))
                                .text_color(p.text_placeholder),
                        )
                    })
                    .into_any_element()
            })
            .collect();
        let columns = RAW_W * page.columns.len() as f32;
        let grid = self.career_grid(
            "career-raw",
            header,
            columns,
            (tr("ROWID"), ROWID_W),
            page.rows.len(),
            cx.processor(|this, range: Range<usize>, _, cx| this.career_raw_rows(range, cx)),
            p,
            cx,
        );
        v_flex().size_full().child(bar).child(grid).into_any_element()
    }

    fn career_raw_rows(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = palette(cx);
        let Some(page) = self.save_editor.open.as_ref().and_then(|o| o.page.as_ref()) else {
            return Vec::new();
        };
        let mut out = Vec::with_capacity(range.len());
        for i in range {
            let Some(row) = page.rows.get(i) else {
                continue;
            };
            let cells: Vec<AnyElement> = page
                .columns
                .iter()
                .zip(&row.cells)
                .map(|(c, v)| {
                    let at = (!c.key && !matches!(v, Cell::Blob(_))).then(|| EditAt::Raw {
                        table: page.table.clone(),
                        rowid: row.rowid,
                        column: c.name.clone(),
                    });
                    let text = match v {
                        Cell::Null => String::new(),
                        Cell::Blob(n) => trf!("{bytes} bytes", bytes = n),
                        v => v.text(),
                    };
                    let id =
                        SharedString::from(format!("career-raw-{}-{}-{}", page.table, row.rowid, c.name));
                    self.career_cell(id, at, Kind::Text, &text, None, RAW_W, p, cx)
                })
                .collect();
            out.push(
                h_flex()
                    .id(SharedString::from(format!("career-raw-row-{}", row.rowid)))
                    .w_full()
                    .h(px(ROW_H))
                    .px(px(12.))
                    .when(i > 0, |d| d.border_t_1().border_color(p.border_variant))
                    .hover(move |s| s.bg(p.hover))
                    .child(
                        div()
                            .w(px(ROWID_W))
                            .flex_shrink_0()
                            .text_size(font_px(12.))
                            .text_color(p.text_placeholder)
                            .child(row.rowid.to_string()),
                    )
                    .children(cells)
                    .into_any_element(),
            );
        }
        out
    }
}
