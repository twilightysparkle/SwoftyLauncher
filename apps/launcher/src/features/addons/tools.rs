use crate::services::library::AddonIcon;
use crate::shell::{Page, SUB_HEIGHT, SUB_HEIGHT_TALL, Shell};
use crate::ui::kit::{Btn, DisplayText, Look, heading, muted};
use crate::ui::scale::{font_px, px, text_scale};
use crate::ui::theme::Palette;
use crate::ui::tokens::space::GUTTER;
use crate::ui::{addon_icon, badge};
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::*;
use std::collections::BTreeMap;
use swofty_core::tools::Permissions;
use swofty_i18n::{tr, trf};

pub(super) const MAX_PINS: usize = 10;
const BAR_ROW_PINS: usize = 5;
const PINS_FILE: &str = "library-pins.json";

fn split_pin_rows<T>(mut items: Vec<T>) -> (Vec<T>, Vec<T>) {
    let rest = items.split_off(BAR_ROW_PINS.min(items.len()));
    (items, rest)
}

fn available_pins<'a>(pins: &'a [String], tools: &'a [&str]) -> impl Iterator<Item = &'a String> {
    pins.iter().filter(|k| tools.contains(&k.as_str()))
}

fn text_width(text: &str) -> f32 {
    text.chars()
        .map(|c| match c {
            'm' | 'w' | 'M' | 'W' => 11.5,
            'i' | 'j' | 'l' | 't' | '.' | ',' | '\'' => 4.5,
            ' ' => 4.,
            c if c >= '\u{1100}' => 14.,
            c if c.is_uppercase() => 9.5,
            _ => 7.2,
        })
        .sum::<f32>()
        * text_scale()
}

pub(crate) fn view_width(label: &str, count: Option<usize>) -> f32 {
    let count = count.map_or(0., |n| 9. + 8. * n.to_string().len() as f32);
    40. + 19. + 9. + text_width(label) * 1.2 + count
}

fn row_width(buttons: impl Iterator<Item = f32>) -> f32 {
    buttons.map(|w| w + 8.).sum::<f32>() - 8.
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct PinLayout {
    pub(crate) rows: usize,
    pub(crate) labels: bool,
    pub(crate) below: bool,
}

impl PinLayout {
    fn new(names: &[&str], content_width: f32, views_width: f32) -> Self {
        let rows = if names.len() > BAR_ROW_PINS { 2 } else { 1 };
        let beside = (content_width - 2. * 20. - views_width) / 2.;
        let labelled = row_width(names.iter().map(|n| 14. + 16. + 8. + text_width(n) + 14.));
        let size = if rows == 1 { 40. } else { 34. };
        let icons = row_width(names.iter().take(BAR_ROW_PINS).map(|_| size));
        let below = icons > beside && (rows == 2 || labelled > beside);
        let room = if below { content_width } else { beside };
        Self {
            rows,
            labels: rows == 1 && labelled <= room,
            below,
        }
    }

    fn small(self) -> bool {
        self.rows == 2 || self.below
    }

    pub(crate) fn height(self) -> f32 {
        let rows = self.rows as f32;
        match (self.below, self.rows) {
            (true, _) => SUB_HEIGHT + 34. * rows + 6. * (rows - 1.) + 10.,
            (false, 1) => SUB_HEIGHT,
            (false, _) => SUB_HEIGHT_TALL,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    Career,
    Race,
    Files,
}

impl Group {
    const ALL: [Group; 3] = [Self::Career, Self::Race, Self::Files];

    fn title(self) -> &'static str {
        match self {
            Self::Career => tr("Your career"),
            Self::Race => tr("While you race"),
            Self::Files => tr("Files and replays"),
        }
    }
}

#[derive(Clone)]
enum Opens {
    Page(Page),
    Standalone(String),
}

#[derive(Clone)]
pub(super) struct ToolEntry {
    key: String,
    name: String,
    line: String,
    by: Option<(String, Option<AddonIcon>)>,
    icon: IconName,
    hue: Hsla,
    group: Group,
    opens: Opens,
}

fn first_sentence(text: &str) -> String {
    let text = text.trim();
    let end = text
        .char_indices()
        .find(|(i, c)| matches!(c, '.' | '!' | '?') && text[i + c.len_utf8()..].starts_with(' '))
        .map_or(text.len(), |(i, c)| i + c.len_utf8());
    let line: String = text[..end].chars().take(110).collect();
    line
}

fn read_pins(path: &std::path::Path, game: &str) -> Vec<String> {
    std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice::<BTreeMap<String, Vec<String>>>(&b).ok())
        .and_then(|mut m| m.remove(game))
        .unwrap_or_default()
}

fn write_pins(path: &std::path::Path, game: &str, pins: &[String]) {
    let mut all: BTreeMap<String, Vec<String>> = std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    all.insert(game.to_owned(), pins.to_vec());
    if let Ok(text) = serde_json::to_vec_pretty(&all)
        && let Err(e) = std::fs::write(path, text)
    {
        crate::app::app_log::action("save pinned tools").failed(&e);
    }
}

fn group_of(name: &str, icon: IconName) -> Group {
    let name = name.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| name.contains(w));
    if has(&["replay", "import", "file", "save", "folder", "export", "track"]) {
        return Group::Files;
    }
    if has(&[
        "overlay",
        "display",
        "broadcast",
        "hud",
        "wheel",
        "timing",
        "radio",
        "engineer",
    ]) {
        return Group::Race;
    }
    if has(&[
        "career", "grid", "driver", "team", "database", "db ", "season", "calendar",
    ]) {
        return Group::Career;
    }
    match icon {
        IconName::Upload
        | IconName::FolderOpen
        | IconName::Copy
        | IconName::Package
        | IconName::Eraser
        | IconName::Map
        | IconName::Layers
        | IconName::RotateCcw
        | IconName::ArrowRightLeft => Group::Files,
        IconName::Gauge
        | IconName::Flag
        | IconName::Timer
        | IconName::Play
        | IconName::Activity
        | IconName::Clock
        | IconName::Car
        | IconName::CloudRain
        | IconName::Trophy => Group::Race,
        _ => Group::Career,
    }
}

impl Shell {
    fn pin_key_path(&self) -> std::path::PathBuf {
        self.store.root.join(PINS_FILE)
    }

    fn pin_game(&self) -> &'static str {
        self.games.active.info().id
    }

    pub(super) fn pinned_keys(&mut self) -> Vec<String> {
        if self.addons.pins.is_none() {
            let pins = read_pins(&self.pin_key_path(), self.pin_game());
            self.addons.pins = Some(pins);
        }
        self.addons.pins.clone().unwrap_or_default()
    }

    fn toggle_pin(&mut self, key: &str, cx: &mut Context<Self>) {
        let mut pins = self.pinned_keys();
        let entries = self.tool_entries(crate::ui::theme::palette(cx));
        let tools: Vec<&str> = entries.iter().map(|e| e.key.as_str()).collect();
        match pins.iter().position(|k| k == key) {
            Some(at) => {
                pins.remove(at);
            }
            None if available_pins(&pins, &tools).count() < MAX_PINS => pins.push(key.to_owned()),
            None => return,
        }
        write_pins(&self.pin_key_path(), self.pin_game(), &pins);
        self.addons.pins = Some(pins);
        cx.notify();
    }

    pub(super) fn tool_entries(&self, p: Palette) -> Vec<ToolEntry> {
        let hues = [
            p.accent_hi,
            gpui_kit::rgb(0x4fd1b0).into(),
            gpui_kit::rgb(0xf4b942).into(),
            gpui_kit::rgb(0xff5fa2).into(),
            gpui_kit::rgb(0xf07b72).into(),
            gpui_kit::rgb(0x63aef5).into(),
        ];
        let mut out: Vec<ToolEntry> = Vec::new();
        let by_addon = |id: &str| -> Option<(String, Option<AddonIcon>)> {
            let m = self.lib().addons.iter().find(|a| a.manifest.id == id)?;
            Some((m.manifest.name.clone(), m.icon.clone()))
        };
        for (i, s) in self.lib().sections.iter().enumerate() {
            if s.is_importer_tracks() {
                continue;
            }
            if s.is_importer() {
                continue;
            }
            let icon = super::super::sections::icon(s.spec.icon);
            let subtitle = self
                .lib()
                .addons
                .iter()
                .find(|a| a.manifest.id == s.addon && !s.is_simplified())
                .and_then(|a| a.manifest.description.as_deref())
                .map(first_sentence)
                .filter(|t| !t.is_empty());
            let by = match s.is_simplified() {
                true => None,
                false => by_addon(&s.addon).or_else(|| Some((s.addon.clone(), None))),
            };
            out.push(ToolEntry {
                key: format!("section:{}/{}", s.addon, s.spec.id),
                name: s.spec.title.clone(),
                line: subtitle.unwrap_or_else(|| trf!("Opens {name}.", name = s.spec.title)),
                by,
                icon,
                hue: hues[0],
                group: group_of(&s.spec.title, icon),
                opens: Opens::Page(Page::Section(i)),
            });
        }
        // The Importer, the DB Editor and the standalone tools are F1 25's.
        if self.games.side().is_none() {
            out.push(ToolEntry {
                key: "importer".into(),
                name: tr("Importer").to_owned(),
                line: tr("Bring addons in from a file or folder.").to_owned(),
                by: None,
                icon: IconName::Download,
                hue: hues[5],
                group: Group::Files,
                opens: Opens::Page(Page::Importer),
            });
            out.push(ToolEntry {
                key: "database".into(),
                name: tr("DB Editor").to_owned(),
                line: tr("Edit the career database directly.").to_owned(),
                by: None,
                icon: IconName::Database,
                hue: hues[1],
                group: Group::Career,
                opens: Opens::Page(Page::Database),
            });
            {
                for t in self.installed_tools() {
                    out.push(ToolEntry {
                        key: format!("tool:{}", t.manifest.id),
                        name: t.manifest.name.clone(),
                        line: t.manifest.description.clone(),
                        by: Some((t.manifest.publisher.clone(), None)),
                        icon: IconName::Wrench,
                        hue: hues[2],
                        group: Group::Files,
                        opens: Opens::Standalone(t.manifest.id.clone()),
                    });
                }
            }
        }
        for e in out.iter_mut() {
            let hash = e.key.bytes().fold(0x811c_9dc5_u32, |h, b| {
                (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
            });
            e.hue = hues[hash as usize % hues.len()];
        }
        out
    }

    fn open_entry(&mut self, opens: &Opens, window: &mut Window, cx: &mut Context<Self>) {
        match opens {
            Opens::Page(page) => self.open_page(*page, cx),
            Opens::Standalone(id) => self.open_tool(id, Permissions::default(), window, cx),
        }
    }

    pub(crate) fn library_bar_right(
        &mut self,
        p: Palette,
        views_width: f32,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, PinLayout)> {
        let keys = self.pinned_keys();
        let entries = self.tool_entries(p);
        let tools: Vec<&str> = entries.iter().map(|e| e.key.as_str()).collect();
        let pinned: Vec<ToolEntry> = available_pins(&keys, &tools)
            .take(MAX_PINS)
            .filter_map(|k| entries.iter().find(|e| &e.key == k).cloned())
            .collect();
        if pinned.is_empty() {
            return None;
        }
        let names: Vec<&str> = pinned.iter().map(|e| e.name.as_str()).collect();
        let layout = PinLayout::new(&names, self.layout.content_width, views_width);
        let buttons: Vec<AnyElement> = pinned
            .into_iter()
            .map(|e| {
                let opens = e.opens.clone();
                let id = SharedString::from(format!("pinned-{}", e.key));
                let on_click = cx.listener(move |this, _, window, cx| this.open_entry(&opens, window, cx));
                let btn = match layout.labels {
                    false => Btn::icon_only(id, e.icon, p).tooltip(e.name.clone()),
                    true => Btn::new(id, e.name.clone(), p).icon(e.icon),
                }
                .on_click(on_click);
                match layout.small() {
                    true => btn.small().into_any_element(),
                    false => btn.into_any_element(),
                }
            })
            .collect();
        let (top, bottom) = split_pin_rows(buttons);
        let row = |buttons: Vec<AnyElement>| h_flex().gap(px(8.)).justify_end().children(buttons);
        let bar = match bottom.is_empty() {
            true => row(top).into_any_element(),
            false => v_flex()
                .gap(px(6.))
                .items_end()
                .child(row(top))
                .child(row(bottom))
                .into_any_element(),
        };
        Some((bar, layout))
    }

    pub(crate) fn library_tools_page(
        &mut self,
        p: Palette,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let pins = self.pinned_keys();
        let entries = self.tool_entries(p);
        let tools: Vec<&str> = entries.iter().map(|e| e.key.as_str()).collect();
        let full = available_pins(&pins, &tools).count() >= MAX_PINS;
        let width = self.layout.content_width - 2. * GUTTER;
        let cols = (((width + 14.) / (350. + 14.)).floor() as usize).clamp(1, 3);
        let mut page = v_flex()
            .id("library-tools-page")
            .size_full()
            .overflow_y_scroll()
            .px(px(GUTTER))
            .pt(px(GUTTER))
            .pb(px(GUTTER))
            .gap(px(28.))
            .child(
                v_flex()
                    .gap(px(6.))
                    .child(heading(tr("My tools"), 44.))
                    .child(
                        div()
                            .text_size(font_px(15.5))
                            .text_color(p.text_muted)
                            .child(tr("Every tool for this game. When an addon brings its own, it shows up here. Pin up to ten to keep them in the bar above, five to a row.")),
                    ),
            );
        for group in Group::ALL {
            let mut cards: Vec<AnyElement> = entries
                .iter()
                .filter(|e| e.group == group)
                .map(|e| self.tool_card(e, pins.contains(&e.key), full, p, cx))
                .collect();
            if group == Group::Files && self.games.side().is_none() {
                cards.push(self.find_more(p, cx));
            }
            if cards.is_empty() {
                continue;
            }
            page = page.child(
                v_flex()
                    .gap(px(12.))
                    .child(heading(group.title(), 26.))
                    .children(grid(cards, cols)),
            );
        }
        page.into_any_element()
    }

    fn find_more(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        v_flex()
            .id("tools-find-more")
            .min_h(px(150.))
            .items_center()
            .justify_center()
            .gap(px(6.))
            .rounded(px(12.))
            .border_2()
            .border_color(p.border)
            .cursor_pointer()
            .hover(move |s| s.border_color(p.tab_discover))
            .child(
                Icon::new(IconName::Compass)
                    .size(px(26.))
                    .text_color(p.tab_discover),
            )
            .child(heading(tr("Find more tools"), 24.))
            .child(muted(tr("Browse addons that add their own"), p))
            .on_click(cx.listener(|this, _, _, cx| this.open_page(Page::Tools, cx)))
            .into_any_element()
    }

    fn tool_card(
        &self,
        e: &ToolEntry,
        pinned: bool,
        full: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let key = e.key.clone();
        let opens = e.opens.clone();
        let accent = p.tab_library;
        let pin = Btn::new(
            SharedString::from(format!("pin-{}", e.key)),
            if pinned { tr("Pinned") } else { tr("Pin") },
            p,
        )
        .small()
        .icon(IconName::Pin)
        .look(match pinned {
            true => Look::Tint(accent.opacity(0.2), accent),
            false => Look::Plain,
        })
        .disabled(full && !pinned)
        .on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            this.toggle_pin(&key, cx)
        }));
        let from: AnyElement = match &e.by {
            Some((name, icon)) => h_flex()
                .gap(px(8.))
                .items_center()
                .child(match icon {
                    Some(icon) => addon_icon(icon, 24., p),
                    None => badge(IconName::Package, 24., p),
                })
                .child(
                    h_flex()
                        .gap(px(4.))
                        .child(tr("Added by"))
                        .child(div().text_color(p.text).child(name.clone())),
                )
                .into_any_element(),
            None => h_flex()
                .gap(px(8.))
                .items_center()
                .child(Icon::new(IconName::ShieldCheck).size(px(15.)))
                .child(tr("Built in"))
                .into_any_element(),
        };
        v_flex()
            .id(SharedString::from(format!("tool-{}", e.key)))
            .flex_1()
            .p(px(20.))
            .gap(px(10.))
            .cursor_pointer()
            .rounded(px(12.))
            .bg(p.surface)
            .hover(move |s| s.bg(p.popover))
            .child(
                h_flex()
                    .gap(px(18.))
                    .items_start()
                    .child(
                        div()
                            .size(px(64.))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(16.))
                            .bg(p.background.blend(e.hue.opacity(0.2)))
                            .child(Icon::new(e.icon).size(px(32.)).text_color(e.hue)),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(4.))
                            .child(
                                h_flex()
                                    .gap(px(10.))
                                    .items_start()
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .display_bold(27.)
                                            .child(e.name.clone()),
                                    )
                                    .child(pin),
                            )
                            .child(
                                div()
                                    .text_size(font_px(15.))
                                    .text_color(p.text_muted)
                                    .child(e.line.clone()),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .mt(px(2.))
                    .pt(px(12.))
                    .border_t_1()
                    .border_color(p.border_variant)
                    .text_size(font_px(13.5))
                    .text_color(p.text_placeholder)
                    .child(from),
            )
            .on_click(cx.listener(move |this, _, window, cx| this.open_entry(&opens, window, cx)))
            .into_any_element()
    }
}

fn grid(cards: Vec<AnyElement>, cols: usize) -> Vec<AnyElement> {
    let mut rows = Vec::new();
    let mut it = cards.into_iter();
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
                .gap(px(14.))
                .items_stretch()
                .children(row.into_iter().map(|c| {
                    div()
                        .flex_1()
                        .flex_basis(px(0.))
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(c)
                }))
                .into_any_element(),
        );
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::{MAX_PINS, PinLayout, available_pins, row_width, split_pin_rows, view_width};
    use crate::ui::scale::{content_width, scale_with};
    use swofty_core::session::UiMode;

    const SHORT: [&str; 5] = ["Career Editor", "Grid Editor", "DB Editor", "Importer", "Replays"];
    const LONG: [&str; 3] = [
        "Championship Standings Editor",
        "Wheel Button Label Designer",
        "Broadcast Overlay Workshop",
    ];

    fn views() -> f32 {
        view_width("Addons", Some(84))
            + view_width("Shaders", None)
            + view_width("Saves", None)
            + view_width("My tools", Some(7))
            + 12.
    }

    fn width(viewport: f32, mode: UiMode, percent: u16, dock_open: bool) -> f32 {
        let dock = if dock_open { 320. } else { 72. };
        content_width(viewport, scale_with(mode, Some(percent))) - dock
    }

    fn lay(names: &[&str], width: f32) -> PinLayout {
        PinLayout::new(names, width, views())
    }

    fn assert_fits(layout: PinLayout, pins: usize, width: f32) {
        assert!(!layout.labels);
        let room = match layout.below {
            true => width,
            false => (width - 40. - views()) / 2.,
        };
        let size = if layout.rows == 2 || layout.below {
            34.
        } else {
            40.
        };
        assert!(row_width((0..pins.min(5)).map(|_| size)) <= room);
    }

    #[test]
    fn tv_mode_keeps_five_pins_clear_of_the_views() {
        let wide = width(1920., UiMode::Tv, 100, true);
        let layout = lay(&SHORT, wide);
        assert!(!layout.below);
        assert_fits(layout, 5, wide);
        let narrow = width(1280., UiMode::Tv, 100, false);
        let layout = PinLayout::new(&SHORT, narrow, views());
        assert!(layout.below);
        assert!(layout.height() > crate::shell::SUB_HEIGHT);
    }

    #[test]
    fn interface_scale_takes_labels_away() {
        assert!(lay(&SHORT[..3], width(1920., UiMode::Pc, 100, false)).labels);
        let scaled = width(1360., UiMode::Pc, 125, false);
        let layout = lay(&SHORT, scaled);
        assert_fits(layout, 5, scaled);
        assert!(!lay(&SHORT[..3], scaled).labels);
    }

    #[test]
    fn the_open_dock_takes_room_from_the_labels() {
        let closed = width(1800., UiMode::Pc, 100, false);
        let open = width(1800., UiMode::Pc, 100, true);
        assert!(lay(&SHORT, closed).labels);
        let layout = lay(&SHORT, open);
        assert!(!layout.below);
        assert_fits(layout, 5, open);
    }

    #[test]
    fn long_names_fall_back_to_icons() {
        let room = width(1920., UiMode::Pc, 100, true);
        assert!(lay(&SHORT[..3], room).labels);
        assert!(!lay(&LONG, room).labels);
    }

    #[test]
    fn six_or_more_pins_take_two_icon_rows() {
        let room = width(3840., UiMode::Pc, 100, false);
        let layout = lay(&["a", "b", "c", "d", "e", "f"], room);
        assert_eq!((layout.rows, layout.labels, layout.below), (2, false, false));
        assert_eq!(layout.height(), crate::shell::SUB_HEIGHT_TALL);
    }

    #[test]
    fn five_pins_stay_one_row() {
        let (top, rest) = split_pin_rows((0..5).collect());
        assert_eq!(top.len(), 5);
        assert!(rest.is_empty());
    }

    #[test]
    fn more_than_five_pins_fill_a_second_row() {
        let (top, rest) = split_pin_rows((0..8).collect());
        assert_eq!(top, vec![0, 1, 2, 3, 4]);
        assert_eq!(rest, vec![5, 6, 7]);
        let (top, rest) = split_pin_rows((0..MAX_PINS).collect());
        assert_eq!((top.len(), rest.len()), (5, 5));
    }

    #[test]
    fn a_missing_tool_does_not_count_and_comes_back() {
        let pins: Vec<String> = ["a", "gone", "b"].map(String::from).to_vec();
        assert_eq!(available_pins(&pins, &["a", "b"]).count(), 2);
        let back: Vec<&String> = available_pins(&pins, &["a", "b", "gone"]).collect();
        assert_eq!(back, ["a", "gone", "b"]);
    }
}
