//! The DB Editor page: the career saves to pick from, then the open save with its sections down the left, the
//! search, and Save, Discard, export and import at the top.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::Input;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::{Disableable, Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::games::f1_manager_24::career::{grid, names, presets, sections};
use swofty_core::games::f1_manager_24::saves::{self, Listed};
use swofty_i18n::{tr, trf};

use super::Place;
use crate::shell::{Page, Shell};
use crate::ui::facet::FILTERS_W;
use crate::ui::motion::{Enter, Motion};
use crate::ui::scale::{Hit, font_px, px};
use crate::ui::theme::{Palette, ScrollArea};
use crate::ui::tokens::space::GUTTER;
use crate::ui::{EmptyState, PageHeader, ProgressBar, label};

const CARD_W: f32 = 300.;
const GAP: f32 = 14.;

/// The sidebar's groups: a title and the sections under it with their icons. A section the core lists that isn't
/// here goes under its own group, after these, with a table icon.
const NAV: [(&str, &[(&str, IconName)]); 4] = [
    ("CAREER", &[("career", IconName::Briefcase)]),
    (
        "PEOPLE",
        &[
            ("drivers", IconName::HardHat),
            ("chiefs", IconName::Wrench),
            ("engineers", IconName::Headset),
            ("aero", IconName::Wind),
            ("directors", IconName::ClipboardList),
        ],
    ),
    (
        "TEAMS",
        &[
            ("teams", IconName::Flag),
            ("facilities", IconName::Building2),
            ("pitcrew", IconName::Timer),
            ("history", IconName::Crown),
            ("ai", IconName::Bot),
            ("car", IconName::Gauge),
            ("parts", IconName::Package),
        ],
    ),
    (
        "SEASON",
        &[
            ("calendar", IconName::CalendarDays),
            ("results", IconName::ListOrdered),
            ("constructors", IconName::Trophy),
            ("records", IconName::Medal),
            ("regulations", IconName::Scale),
        ],
    ),
];

/// A section's title in the launcher's language.
pub(crate) fn section_title(id: &str) -> &'static str {
    match id {
        "career" => tr("Career"),
        "drivers" => tr("Drivers"),
        "chiefs" => tr("Technical chiefs"),
        "engineers" => tr("Race engineers"),
        "aero" => tr("Heads of aerodynamics"),
        "directors" => tr("Sporting directors"),
        "teams" => tr("Teams"),
        "facilities" => tr("Facilities"),
        "pitcrew" => tr("Pit crew"),
        "history" => tr("Team history"),
        "ai" => tr("AI priorities"),
        "car" => tr("Car performance"),
        "parts" => tr("Parts in stock"),
        "calendar" => tr("Calendar"),
        "results" => tr("Race results"),
        "constructors" => tr("Constructors"),
        "records" => tr("Career records"),
        "regulations" => tr("Regulations"),
        other => tr(sections::title(other)),
    }
}

fn group_title(group: &'static str) -> &'static str {
    match group {
        "CAREER" => tr("CAREER"),
        "PEOPLE" => tr("PEOPLE"),
        "TEAMS" => tr("TEAMS"),
        "SEASON" => tr("SEASON"),
        other => tr(other),
    }
}

/// The sidebar's groups: [`NAV`], then every other section the core lists, under its group.
fn nav_groups() -> Vec<(&'static str, Vec<(&'static str, IconName)>)> {
    let mut nav: Vec<(&'static str, Vec<(&'static str, IconName)>)> =
        NAV.iter().map(|(g, items)| (*g, items.to_vec())).collect();
    for s in sections::list() {
        if nav
            .iter()
            .any(|(_, items)| items.iter().any(|(id, _)| *id == s.id))
        {
            continue;
        }
        match nav.iter_mut().find(|(g, _)| *g == s.group) {
            Some((_, items)) => items.push((s.id, IconName::Table2)),
            None => nav.push((s.group, vec![(s.id, IconName::Table2)])),
        }
    }
    nav
}

pub(super) fn nav_row(
    id: impl Into<SharedString>,
    icon: IconName,
    title: impl Into<SharedString>,
    active: bool,
    p: Palette,
) -> Stateful<Div> {
    h_flex()
        .id(ElementId::Name(id.into()))
        .h(px(32.))
        .px(px(10.))
        .gap(px(9.))
        .flex_shrink_0()
        .rounded(px(6.))
        .cursor_pointer()
        .text_size(font_px(13.))
        .map(|d| match active {
            true => d
                .bg(p.selected)
                .text_color(p.text)
                .font_weight(FontWeight::MEDIUM),
            false => d
                .text_color(p.text_muted)
                .hover(move |s| s.bg(p.hover).text_color(p.text)),
        })
        .child(
            Icon::new(icon)
                .size(px(15.))
                .text_color(if active { p.accent } else { p.text_placeholder }),
        )
        .child(div().flex_1().min_w_0().truncate().child(title.into()))
}

/// A sidebar row with what it has of the search: how many rows match, or dimmed for none.
fn hit_count(row: Stateful<Div>, n: usize, p: Palette) -> Stateful<Div> {
    match n {
        0 => row.opacity(0.45),
        n => row.child(
            div()
                .flex_shrink_0()
                .text_size(font_px(11.))
                .text_color(p.text_placeholder)
                .child(n.to_string()),
        ),
    }
}

/// The manager, team, date and round a save's load screen shows.
pub(crate) fn describe(l: &Listed, season_team: Option<&String>) -> (String, String, String) {
    match &l.meta {
        Some(m) => (
            format!("{} {}", m.first_name, m.last_name).trim().to_owned(),
            season_team.map_or_else(|| names::spaced(&names::pretty(&m.team)), Clone::clone),
            trf!(
                "{date} · Race {round} of {races}",
                date = names::shown(m.day),
                round = m.current_race,
                races = m.races_in_season
            ),
        ),
        None => (l.name.clone(), String::new(), String::new()),
    }
}

impl Shell {
    pub(crate) fn save_editor_page(&mut self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        match self.save_editor.open.is_some() {
            true => self.career_editor(p, cx),
            false => self.career_saves(p, cx),
        }
    }

    fn career_saves(&mut self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let e = &self.save_editor;
        let folder = e.folder.clone();
        let backups = self.store.root.join(saves::BACKUPS);
        let actions = h_flex()
            .gap(px(8.))
            .when_some(folder.clone(), |row, folder| {
                row.child(
                    Button::new("career-open-folder")
                        .ghost()
                        .tap_sm()
                        .icon(IconName::FolderOpen)
                        .label(tr("Open saves folder"))
                        .on_click(move |_, _, cx| crate::services::reveal::show(&folder, cx)),
                )
            })
            .child(
                Button::new("career-backups")
                    .ghost()
                    .tap_sm()
                    .icon(IconName::ArchiveRestore)
                    .label(tr("Backups"))
                    .on_click(move |_, _, cx| {
                        std::fs::create_dir_all(&backups).ok();
                        crate::services::reveal::show(&backups, cx);
                    }),
            )
            .child(
                Button::new("career-refresh")
                    .ghost()
                    .tap_sm()
                    .icon(IconName::RefreshCw)
                    .label(tr("Refresh"))
                    .loading(e.listing)
                    .disabled(e.listing)
                    .on_click(cx.listener(|this, _, _, cx| this.list_career_saves(cx))),
            );
        let header = PageHeader::new(Page::SaveEditor.label())
            .subtitle(tr(
                "Edit your F1 Manager 2024 careers: drivers, staff, teams, cars and the calendar. A save is backed up before it's written.",
            ))
            .actions(actions);
        let body = if !e.checked {
            EmptyState::new(IconName::Database, tr("Looking for your saves"))
                .body(tr("Reading F1 Manager 2024's saves folder…"))
                .into_any_element()
        } else if folder.is_none() {
            EmptyState::new(IconName::FolderOpen, tr("F1 Manager 2024's saves weren't found"))
                .body(tr(
                    "Play F1 Manager 2024 once and save a career, then refresh. The saves are in the game's folder under AppData\\Local\\F1Manager24.",
                ))
                .into_any_element()
        } else if e.listed.is_empty() {
            EmptyState::new(IconName::Database, tr("No career saves yet"))
                .body(tr(
                    "Start a career in F1 Manager 2024 and save it. Its saves show here, ready to edit.",
                ))
                .into_any_element()
        } else {
            self.career_save_cards(p, cx)
        };
        let banner = self.career_gate_banner();
        v_flex()
            .size_full()
            .child(header)
            .children(banner)
            .when(self.save_editor.rooms, |page| {
                page.child(
                    div()
                        .flex_shrink_0()
                        .px(px(GUTTER))
                        .pb(px(12.))
                        .text_size(font_px(13.))
                        .text_color(p.text_muted)
                        .child(tr("Careers from rooms are under Multiplayer.")),
                )
            })
            .child(body)
            .into_any_element()
    }

    fn career_save_cards(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let width = self.layout.content_width - GUTTER * 2.;
        let columns = ((width + GAP) / (CARD_W + GAP)).floor().max(1.) as usize;
        let card_w = ((width - GAP * (columns - 1) as f32) / columns as f32).floor() - 1.;
        let cards: Vec<AnyElement> = self
            .save_editor
            .listed
            .iter()
            .enumerate()
            .map(|(i, l)| self.career_save_card(i, l, card_w, p, cx))
            .collect();
        let mut rows: Vec<AnyElement> = Vec::new();
        let mut cards = cards.into_iter().peekable();
        while cards.peek().is_some() {
            let chunk: Vec<AnyElement> = cards.by_ref().take(columns).collect();
            rows.push(
                h_flex()
                    .flex_shrink_0()
                    .items_stretch()
                    .gap(px(GAP))
                    .children(chunk)
                    .into_any_element(),
            );
        }
        self.save_editor
            .smooth
            .area(
                "career-saves-scroll",
                v_flex()
                    .id("career-saves")
                    .px(px(GUTTER))
                    .pb(px(24.))
                    .gap(px(GAP))
                    .child(label(tr("CAREER SAVES"), p))
                    .children(rows),
                &self.save_editor.scroll,
                cx,
            )
            .into_any_element()
    }

    fn career_save_card(
        &self,
        i: usize,
        l: &Listed,
        w: f32,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (manager, team, when) = describe(l, self.save_editor.season_teams.get(&l.path));
        let opening = self.save_editor.opening.as_ref() == Some(&l.path);
        let busy = self.save_editor.opening.is_some();
        let progress = l
            .meta
            .as_ref()
            .filter(|m| m.races_in_season > 0)
            .map(|m| (m.current_race.max(1) - 1) as f32 / m.races_in_season as f32);
        let path = l.path.clone();
        let modified = crate::ui::format::ago_since(l.modified as f64);
        v_flex()
            .id(SharedString::from(format!("career-save-{i}")))
            .w(px(w))
            .p(px(16.))
            .gap(px(10.))
            .rounded(px(10.))
            .border_1()
            .border_color(p.border_variant)
            .bg(p.surface)
            .cursor_pointer()
            .hover(move |s| s.border_color(p.tab_editor).bg(p.hover))
            .on_click(cx.listener(move |this, _, window, cx| this.open_career(path.clone(), window, cx)))
            .child(
                h_flex()
                    .gap(px(12.))
                    .child(crate::ui::face(None, &manager, &manager, 40., p))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(font_px(15.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child(manager),
                            )
                            .child(
                                div()
                                    .text_size(font_px(13.))
                                    .text_color(p.text_muted)
                                    .truncate()
                                    .child(team),
                            ),
                    )
                    .child(
                        Button::new(SharedString::from(format!("career-save-open-{i}")))
                            .outline()
                            .tap_sm()
                            .label(tr("Open"))
                            .loading(opening)
                            .disabled(busy),
                    ),
            )
            .child(div().text_size(font_px(13.)).child(when))
            .children(self.career_type_chip(l, p))
            .children(progress.map(|f| ProgressBar::new(f).color(p.tab_editor).height(4.)))
            .child(
                h_flex()
                    .gap(px(8.))
                    .text_size(font_px(12.))
                    .text_color(p.text_placeholder)
                    .child(format!("{}.sav", l.name))
                    .child("·")
                    .child(modified)
                    .child("·")
                    .child(crate::ui::format::size(l.size)),
            )
            .enter_nth(
                SharedString::from(format!("career-save-enter-{i}")),
                i,
                Enter::RISE,
            )
    }

    /// A save's career type under its date, as plain text; the shared career card goes here once it is in feat.
    fn career_type_chip(&self, l: &Listed, p: Palette) -> Option<AnyElement> {
        let c = l.career.as_ref()?;
        Some(
            div()
                .text_size(font_px(12.))
                .text_color(p.text_muted)
                .truncate()
                .child(self.career_type_label(c))
                .into_any_element(),
        )
    }

    /// `2021 Season · SWOFTY 2021` for a type an addon adds, `F1 Manager 2024` for the stock career.
    pub(crate) fn career_type_label(
        &self,
        c: &swofty_core::games::f1_manager_24::saves::career_type::CareerType,
    ) -> String {
        match (&c.addon, c.is_stock()) {
            (Some(addon), false) => {
                let name = self
                    .games
                    .side()
                    .and_then(|s| s.listing.addons.iter().find(|a| &a.manifest.id == addon))
                    .map_or(addon.as_str(), |a| a.manifest.name.as_str());
                format!("{} · {name}", c.name)
            }
            _ => c.name.clone(),
        }
    }

    fn career_editor(&mut self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let header = self.career_header(p, cx);
        let banner = self.career_gate_banner();
        let nav = self.career_nav(p, cx);
        let body = self.career_body(p, cx);
        v_flex()
            .size_full()
            .child(header)
            .children(banner)
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_start()
                    .pl(px(GUTTER))
                    .pb(px(20.))
                    .gap(px(20.))
                    .child(nav)
                    .child(v_flex().flex_1().min_w_0().h_full().pr(px(GUTTER)).child(body)),
            )
            .into_any_element()
    }

    fn career_header(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let e = &self.save_editor;
        let Some(open) = e.open.as_ref() else {
            return div().into_any_element();
        };
        let meta = open.career.as_ref().and_then(|c| c.meta());
        let subtitle = match &meta {
            Some(m) => {
                let manager = format!("{} {}", m.first_name, m.last_name);
                trf!(
                    "{save} · {manager} · {team} · {date}",
                    save = open.name,
                    manager = manager.trim(),
                    team = open
                        .career
                        .as_ref()
                        .and_then(|c| c.season_team())
                        .unwrap_or_else(|| names::spaced(&names::pretty(&m.team))),
                    date = names::shown(m.day)
                )
            }
            None => open.name.clone(),
        };
        let dirty = open.dirty();
        let editable = e.editable();
        let readable = e.readable();
        let why = e.why_not();
        let undoable = open.career.as_ref().and_then(|c| c.undoable()).map(str::to_owned);
        let status = open.auto.status(dirty, e.saving, why);
        let revertable = open.auto.session.is_some();
        let presets: Vec<&'static presets::Preset> = presets::PRESETS.iter().filter(|p| p.proven).collect();
        let tools = !presets.is_empty() || grid::PROVEN;
        let shell = cx.entity().downgrade();
        let actions = h_flex()
            .gap(px(8.))
            .child(
                Button::new("career-close")
                    .ghost()
                    .tap_sm()
                    .icon(IconName::ArrowLeft)
                    .label(tr("All saves"))
                    .disabled(e.saving)
                    .on_click(cx.listener(|this, _, window, cx| this.close_career(window, cx))),
            )
            .when(tools, |a| {
                a.child(
                    Button::new("career-tools")
                        .ghost()
                        .tap_sm()
                        .icon(IconName::Sparkles)
                        .label(tr("Tools"))
                        .dropdown_caret(true)
                        .disabled(!readable)
                        .when_some(why, |b, why| b.tooltip(why))
                        .dropdown_menu_with_anchor(Anchor::TopRight, move |mut menu, _, _| {
                            for preset in &presets {
                                let shell = shell.clone();
                                let id = preset.id;
                                menu = menu.item(
                                    PopupMenuItem::new(tr(preset.title)).disabled(!editable).on_click(
                                        move |_, _, cx| {
                                            shell.update(cx, |this, cx| this.career_preset(id, cx)).ok();
                                        },
                                    ),
                                );
                            }
                            if grid::PROVEN {
                                if !presets.is_empty() {
                                    menu = menu.separator();
                                }
                                let export = shell.clone();
                                let import = shell.clone();
                                menu = menu
                                    .item(PopupMenuItem::new(tr("Export grid…")).on_click(
                                        move |_, window, cx| {
                                            export
                                                .update(cx, |this, cx| this.career_grid_export(window, cx))
                                                .ok();
                                        },
                                    ))
                                    .item(
                                        PopupMenuItem::new(tr("Import grid…"))
                                            .disabled(!editable)
                                            .on_click(move |_, window, cx| {
                                                import
                                                    .update(cx, |this, cx| {
                                                        this.career_grid_import(window, cx)
                                                    })
                                                    .ok();
                                            }),
                                    );
                            }
                            menu
                        }),
                )
            })
            .child(
                Button::new("career-export")
                    .ghost()
                    .tap_sm()
                    .icon(IconName::Download)
                    .label(tr("Export database"))
                    .disabled(!readable)
                    .on_click(cx.listener(|this, _, window, cx| this.career_export(window, cx))),
            )
            .child(
                Button::new("career-import")
                    .ghost()
                    .tap_sm()
                    .icon(IconName::Upload)
                    .label(tr("Import database"))
                    .disabled(!editable)
                    .when_some(why, |b, why| b.tooltip(why))
                    .on_click(cx.listener(|this, _, window, cx| this.career_import(window, cx))),
            )
            .child(
                Button::new("career-undo")
                    .ghost()
                    .tap_sm()
                    .icon(IconName::Undo2)
                    .label(tr("Undo"))
                    .when_some(undoable.clone().filter(|_| why.is_none()), |b, what| {
                        b.tooltip(trf!("Undo {what}", what = what))
                    })
                    .when_some(why, |b, why| b.tooltip(why))
                    .disabled(!editable || undoable.is_none())
                    .on_click(cx.listener(|this, _, _, cx| this.career_undo(cx))),
            )
            .child(
                Button::new("career-revert")
                    .outline()
                    .tap_sm()
                    .icon(IconName::RotateCcw)
                    .label(tr("Undo changes since you opened it"))
                    .disabled(!editable || !revertable)
                    .when_some(why.filter(|_| revertable), |b, why| b.tooltip(why))
                    .on_click(cx.listener(|this, _, window, cx| this.career_revert_ask(window, cx))),
            );
        let colour = match status.trouble() {
            true => p.warning,
            false => p.text_muted,
        };
        let actions = h_flex()
            .gap(px(12.))
            .items_center()
            .child(div().text_sm().text_color(colour).child(status.text()))
            .child(actions);
        PageHeader::new(Page::SaveEditor.label())
            .subtitle(subtitle)
            .actions(actions)
            .into_any_element()
    }

    fn career_nav(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(open) = self.save_editor.open.as_ref() else {
            return div().into_any_element();
        };
        let place = open.place.clone();
        let words = names::terms(self.save_editor.search.read(cx).value().trim());
        let groups: Vec<AnyElement> = nav_groups()
            .into_iter()
            .map(|(group, items)| {
                let rows: Vec<AnyElement> = items
                    .iter()
                    .map(|(id, icon)| {
                        let id: &'static str = id;
                        nav_row(
                            format!("career-nav-{id}"),
                            *icon,
                            section_title(id),
                            place == Place::Section(id),
                            p,
                        )
                        .when_some(open.hits(Some(id), &words), |row, n| hit_count(row, n, p))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.career_go(Place::Section(id), window, cx)
                        }))
                        .into_any_element()
                    })
                    .collect();
                v_flex()
                    .gap(px(2.))
                    .child(label(group_title(group), p).px(px(10.)).pb(px(4.)))
                    .children(rows)
                    .into_any_element()
            })
            .collect();
        let tables = matches!(place, Place::Tables | Place::Table(_));
        v_flex()
            .w(px(FILTERS_W))
            .flex_shrink_0()
            .h_full()
            .gap(px(16.))
            .child(
                Input::new(&self.save_editor.search)
                    .tap_sm()
                    .cleanable(true)
                    .prefix(
                        Icon::new(IconName::Search)
                            .size(px(14.))
                            .text_color(p.text_placeholder),
                    ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .scroll_y("career-nav")
                    .pr(px(10.))
                    .gap(px(16.))
                    .children(groups)
                    .child(self.career_nav_inbox(&place, p, cx))
                    .child(
                        v_flex()
                            .gap(px(2.))
                            .child(label(tr("DATABASE"), p).px(px(10.)).pb(px(4.)))
                            .child(
                                nav_row("career-nav-tables", IconName::Table2, tr("All tables"), tables, p)
                                    .when_some(open.hits(None, &words), |row, n| hit_count(row, n, p))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.career_go(Place::Tables, window, cx)
                                    })),
                            ),
                    ),
            )
            .into_any_element()
    }

    fn career_body(&mut self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(open) = self.save_editor.open.as_ref() else {
            return div().into_any_element();
        };
        if let Some(trouble) = open.trouble.clone() {
            return EmptyState::new(
                IconName::CircleAlert,
                tr("This part of the career couldn't be read"),
            )
            .body(trouble)
            .into_any_element();
        }
        let key = match &open.place {
            Place::Section(s) => format!("career-view-section-{s}"),
            Place::Inbox => "career-view-inbox".to_owned(),
            Place::Tables => "career-view-tables".to_owned(),
            Place::Table(_) => "career-view-table".to_owned(),
        };
        let view = match open.place.clone() {
            Place::Section(_) if open.people() && open.layout == super::Layout::Cards => {
                self.career_people(p, cx)
            }
            Place::Section("career") => self.career_sheet(p, cx),
            Place::Section(_) => self.career_section(p, cx),
            Place::Inbox => self.career_inbox(p, cx),
            Place::Tables => self.career_tables(p, cx),
            Place::Table(_) => self.career_table(p, cx),
        };
        div()
            .size_full()
            .child(view)
            .enter(SharedString::from(key), Enter::Rise(6.))
    }
}
