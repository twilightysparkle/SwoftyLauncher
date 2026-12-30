use super::drag::DropAt;
use crate::services::library::{Changes, Source, Type};
use crate::shell::Shell;
use crate::shell::notices::Notification;
use crate::ui::scale::px;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::time::Instant;
use swofty_core::manifest::Category;
use swofty_core::profile::conflicts::Report;
use swofty_core::profile::folders::Key;
use swofty_core::profile::order;
use swofty_i18n::{tr, trn};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum State {
    On,
    Off,
    Update,
}

impl State {
    pub(super) const ALL: [State; 3] = [Self::On, Self::Off, Self::Update];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::On => "On",
            Self::Off => tr("Off"),
            Self::Update => tr("Updates"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Group {
    Category,
    Type,
    Source,
    State,
    Conflicts,
}

impl Group {
    pub(super) const ALL: [Group; 5] = [
        Self::Category,
        Self::Type,
        Self::Source,
        Self::State,
        Self::Conflicts,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum Facet {
    Category(Option<Category>),
    Type(Type),
    Source(Source),
    State(State),
    Conflicts,
}

impl Facet {
    pub(super) fn group(self) -> Group {
        match self {
            Self::Category(_) => Group::Category,
            Self::Type(_) => Group::Type,
            Self::Source(_) => Group::Source,
            Self::State(_) => Group::State,
            Self::Conflicts => Group::Conflicts,
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Category(Some(c)) => c.label(),
            Self::Category(None) => tr("Uncategorised"),
            Self::Type(t) => t.label(),
            Self::Source(s) => s.label(),
            Self::State(s) => s.label(),
            Self::Conflicts => tr("Has conflicts"),
        }
    }
}

/// The facets of `group` that are chosen.
pub(super) fn chosen(facets: &BTreeSet<Facet>, group: Group) -> Vec<Facet> {
    facets.iter().copied().filter(|f| f.group() == group).collect()
}

/// Makes `pick` the only chosen facet of `group`, or chooses none of it.
pub(super) fn pick(facets: &mut BTreeSet<Facet>, group: Group, pick: Option<Facet>) {
    facets.retain(|f| f.group() != group);
    facets.extend(pick.filter(|f| f.group() == group));
}

/// Chooses `f` when it isn't chosen, and the other way round.
pub(super) fn flip(facets: &mut BTreeSet<Facet>, f: Facet) {
    if !facets.remove(&f) {
        facets.insert(f);
    }
}

/// Addons that load first, in this order: SwoftyMod, then Simplified for Swofty.
/// They make up Built In, and nothing is placed above them.
pub(super) const PINNED: [&str; 2] = [
    swofty_core::addons::builtin::CORE_ID,
    swofty_core::updates::managed::ID,
];

#[derive(Clone, PartialEq)]
pub(super) enum AddonListItem {
    Heading,
    Folder {
        key: Key,
        at: usize,
        count: usize,
        on: usize,
        open: bool,
        members: Vec<String>,
    },
    Addon {
        index: usize,
        id: String,
        position: Option<usize>,
        at: usize,
        nested: Option<(Key, usize)>,
    },
    Detail(String),
    End,
    Empty,
    BrokenHeading,
    Broken(usize),
}

impl AddonListItem {
    /// Whether it belongs to the folder above it: an addon in it, or the panel open under one.
    pub(super) fn inside(&self) -> bool {
        matches!(self, Self::Addon { nested: Some(_), .. } | Self::Detail(_))
    }

    fn key(&self) -> String {
        match self {
            Self::Heading => "heading".to_owned(),
            Self::Folder { key, .. } => format!("folder:{key:?}"),
            Self::Addon { id, .. } => format!("addon:{id}"),
            Self::Detail(id) => format!("detail:{id}"),
            Self::End => "end".to_owned(),
            Self::Empty => "empty".to_owned(),
            Self::BrokenHeading => "broken-heading".to_owned(),
            Self::Broken(i) => format!("broken:{i}"),
        }
    }
}

pub(super) fn anchor(old: &[AddonListItem], new: &[AddonListItem], top: usize) -> Option<(usize, bool)> {
    let at: HashMap<String, usize> = new.iter().enumerate().map(|(i, item)| (item.key(), i)).collect();
    old.get(top..)?
        .iter()
        .enumerate()
        .find_map(|(n, item)| at.get(&item.key()).map(|&ix| (ix, n == 0)))
}

/// The open folder whose rows fill the top of the list while its own heading is above it, given the item at the top
/// and whether that item is cut off.
pub(super) fn folder_above(items: &[AddonListItem], top: usize, cut: bool) -> Option<usize> {
    let at = items.get(..=top)?.iter().rposition(|item| !item.inside())?;
    let open = matches!(items[at], AddonListItem::Folder { open: true, .. });
    (open && (at < top || cut)).then_some(at)
}

/// The addon rows the list shows, top to bottom.
pub(super) fn shown_addons(items: &[AddonListItem]) -> Vec<&str> {
    items
        .iter()
        .filter_map(|item| match item {
            AddonListItem::Addon { id, .. } => Some(id.as_str()),
            _ => None,
        })
        .collect()
}

/// The list index of `id`'s row.
pub(super) fn row_of(items: &[AddonListItem], id: &str) -> Option<usize> {
    items
        .iter()
        .position(|item| matches!(item, AddonListItem::Addon { id: at, .. } if at == id))
}

/// Where Back from the panel open inline under row `row` scrolls the list: to where it was
/// when that panel opened, or else to the row itself when it's above the top of the list.
pub(super) fn back_offset(
    opened_from: Option<&(String, ListOffset)>,
    id: &str,
    row: usize,
    top: ListOffset,
) -> Option<ListOffset> {
    match opened_from {
        Some((at, offset)) if at == id && offset.item_ix <= row => Some(*offset),
        _ => (top.item_ix > row).then_some(ListOffset {
            item_ix: row,
            offset_in_item: px(0.),
        }),
    }
}

/// How the list is ordered: by load order, in folders, or flat by one of the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Sort {
    #[default]
    LoadOrder,
    Name,
    Author,
    OnFirst,
}

impl Sort {
    pub(super) const ALL: [Sort; 4] = [Self::LoadOrder, Self::Name, Self::Author, Self::OnFirst];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::LoadOrder => tr("Load order"),
            Self::Name => tr("Name"),
            Self::Author => tr("Author"),
            Self::OnFirst => tr("On first"),
        }
    }
}

/// What `sort` orders an addon by; ties keep load order.
pub(super) fn sort_key(sort: Sort, name: &str, author: &str, on: bool) -> (bool, String, String) {
    match sort {
        Sort::LoadOrder => (false, String::new(), String::new()),
        Sort::Name => (false, name.to_lowercase(), String::new()),
        Sort::Author => (false, author.to_lowercase(), name.to_lowercase()),
        Sort::OnFirst => (!on, String::new(), String::new()),
    }
}

/// The views of the panel of an addon with settings, its settings first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Tab {
    Settings,
    About,
    Changelog,
    Conflicts,
}

impl Tab {
    pub(super) const ALL: [Tab; 4] = [Self::Settings, Self::About, Self::Changelog, Self::Conflicts];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Settings => tr("Settings"),
            Self::About => tr("About"),
            Self::Changelog => tr("Changelog"),
            Self::Conflicts => tr("Conflicts"),
        }
    }
}

/// How much of the page the addon workspace takes: most of it, a fixed column beside the list, or none.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(super) enum Room {
    Big,
    #[default]
    Medium,
}

pub(crate) struct AddonsPage {
    pub(super) room: Room,
    /// How wide the list is drawn, which sets how wide the category box on its rows is.
    pub(super) list_w: f32,
    pub(super) search: Entity<InputState>,
    pub(super) searching: bool,
    pub(super) window: AnyWindowHandle,
    pub(super) facets: BTreeSet<Facet>,
    pub(super) sort: Sort,
    pub(super) scroll: ListState,
    pub(super) smooth: crate::ui::scroll::SmoothScroll,
    pub(super) list_items: Vec<AddonListItem>,
    /// How many addons the search and filters show, of how many are listed.
    pub(super) shown: (usize, usize),
    pub(super) seen: Option<Instant>,
    pub(super) list_sig: String,
    pub(super) list_gen: u32,
    pub(super) list_changed: Option<Instant>,
    pub(super) list_drawn: Option<usize>,
    pub(super) folder_opened: Option<(String, u32, Instant)>,
    pub(super) capture: Option<super::keybinds::Capture>,
    pub(super) scroll_pending: bool,
    /// The addon a row click opened, and where the list was scrolled then.
    pub(super) opened_from: Option<(String, ListOffset)>,
    pub(super) tab: Tab,
    /// The addon whose whole description the panel shows.
    pub(super) more: Option<String>,
    /// The settings whose whole description the panel shows, as `addon.setting`.
    pub(super) more_settings: HashSet<String>,
    /// The addon last shown in the side panel, which it goes back to.
    pub(super) picked: Option<String>,
    pub(super) panel_hidden: bool,
    pub(super) animating: bool,
    pub(super) read_at: Option<Instant>,
    pub(super) open_pairs: HashSet<(String, String)>,
    pub(super) details: HashSet<(String, String)>,
    pub(super) all_items: HashSet<(String, String)>,
    pub(super) advanced: bool,
    pub(super) pins: Option<Vec<String>>,
    pub(super) changes: HashMap<String, Changes>,
    pub(super) drop: Option<DropAt>,
    pub(super) selection: super::select::Selection,
    pub(super) ctrl: bool,
    /// From the core's reports of the last session: each addon's status lines, and the registry
    /// conflicts with the addons each is about.
    pub(super) status: std::collections::BTreeMap<String, Vec<String>>,
    pub(super) registry_conflicts: Vec<(Vec<String>, swofty_core::stdlib::reports::Conflict)>,
    pub(super) diagnosis: order::Diagnosis,
    pub(super) problems_key: Option<(Instant, u64, u64)>,
    pub(super) careers: Vec<swofty_core::stdlib::careers::Career>,
    pub(super) _search: Subscription,
    pub(crate) conflicts: Conflicts,
    pub(crate) toasts: Vec<Notification>,
}

impl AddonsPage {
    pub(crate) fn cancel_scroll(&self) {
        self.smooth.cancel();
    }

    /// Lists only the addons that have an update, as the updates strip's Show does.
    pub(crate) fn show_updates(&mut self) {
        pick(&mut self.facets, Group::State, Some(Facet::State(State::Update)));
    }

    pub(crate) fn new(window: &mut Window, cx: &mut Context<Shell>) -> Self {
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(tr("Search your addons by name, author or ID"))
        });
        let changed = cx.subscribe(&search, |this, _, e: &InputEvent, cx| match e {
            InputEvent::Change => cx.notify(),
            InputEvent::Focus => {
                this.addons.searching = true;
                cx.notify();
            }
            InputEvent::Blur => {
                this.addons.searching = false;
                cx.notify();
            }
            InputEvent::PressEnter { .. } => {}
        });
        Self {
            search,
            searching: false,
            window: window.window_handle(),
            facets: BTreeSet::new(),
            sort: Sort::LoadOrder,
            scroll: ListState::new(0, ListAlignment::Top, px(200.)),
            smooth: Default::default(),
            list_items: Vec::new(),
            shown: (0, 0),
            seen: None,
            list_sig: String::new(),
            list_gen: 0,
            list_changed: None,
            list_drawn: None,
            folder_opened: None,
            capture: None,
            scroll_pending: false,
            opened_from: None,
            tab: Tab::Settings,
            more: None,
            more_settings: HashSet::new(),
            picked: None,
            panel_hidden: false,
            animating: false,
            read_at: None,
            open_pairs: HashSet::new(),
            details: HashSet::new(),
            all_items: HashSet::new(),
            advanced: false,
            pins: None,
            room: Room::default(),
            list_w: 800.,
            changes: HashMap::new(),
            drop: None,
            selection: Default::default(),
            ctrl: false,
            status: Default::default(),
            registry_conflicts: Vec::new(),
            diagnosis: order::Diagnosis::empty(),
            problems_key: None,
            careers: Vec::new(),
            _search: changed,
            conflicts: Conflicts::default(),
            toasts: Vec::new(),
        }
    }

    pub(crate) fn clear_selection(&mut self) -> bool {
        let had = !self.selection.is_empty();
        self.selection.clear();
        had
    }

    pub(super) fn extend_selection(&mut self, id: &str) {
        self.selection.extend(&shown_addons(&self.list_items), id);
    }

    pub(super) fn ticking(&self) -> bool {
        self.ctrl || !self.selection.is_empty()
    }

    pub(super) fn clear_search(&self, cx: &mut App) {
        let (input, window) = (self.search.clone(), self.window);
        cx.defer(move |cx| {
            window
                .update(cx, |_, window, cx| {
                    input.update(cx, |s, cx| s.set_value("", window, cx))
                })
                .ok();
        });
    }
}

/// The last conflict check of the active profile, and whether one is running now.
#[derive(Default)]
pub(crate) struct Conflicts {
    pub(super) report: Option<Report>,
    pub(crate) checking: bool,
}

impl Conflicts {
    pub(super) fn begin(&mut self, blocked: bool) -> bool {
        if self.checking || blocked {
            return false;
        }
        self.checking = true;
        true
    }

    /// Takes a finished check of `profile`'s build, keeping its report while that profile is still
    /// active, and returns the notice that says how it went.
    pub(super) fn take(&mut self, active: &str, result: Result<Report, String>) -> Notification {
        self.checking = false;
        match result {
            Ok(report) => {
                let text = match report.pairs.len() {
                    0 => tr("No conflicts between addons").to_owned(),
                    n => trn(n, "Found {count} conflict", "Found {count} conflicts"),
                };
                if report.profile == active {
                    self.report = Some(report);
                }
                Notification::success(text)
            }
            Err(e) => Notification::error(e).title(tr("Could not check conflicts")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AddonListItem, Conflicts, Facet, Group, Sort, State, anchor, back_offset, chosen, flip, folder_above,
        pick, row_of, shown_addons, sort_key,
    };
    use crate::services::library::Source;
    use gpui_kit::{ListOffset, px};
    use std::collections::BTreeSet;
    use swofty_core::profile::conflicts::Report;
    use swofty_core::profile::folders::Key;

    fn addon(id: &str, index: usize) -> AddonListItem {
        AddonListItem::Addon {
            index,
            id: id.to_owned(),
            position: None,
            at: index,
            nested: None,
        }
    }

    #[test]
    fn a_folder_heading_stays_while_its_rows_are_at_the_top() {
        let key = swofty_core::profile::folders::Key::BuiltIn;
        let folder = |open| AddonListItem::Folder {
            key: key.clone(),
            at: 0,
            count: 2,
            on: 1,
            open,
            members: Vec::new(),
        };
        let row = |id: &str, nested: bool| AddonListItem::Addon {
            index: 0,
            id: id.to_owned(),
            position: None,
            at: 0,
            nested: nested.then(|| (key.clone(), 0)),
        };
        let items = [
            folder(true),
            row("a", true),
            row("b", true),
            row("c", false),
            folder(false),
        ];
        assert_eq!(folder_above(&items, 0, false), None);
        assert_eq!(folder_above(&items, 0, true), Some(0));
        assert_eq!(folder_above(&items, 2, false), Some(0));
        assert_eq!(folder_above(&items, 3, true), None);
        assert_eq!(folder_above(&items, 4, true), None);
        assert_eq!(folder_above(&items, 9, true), None);
    }

    #[test]
    fn anchor_follows_an_addon_whose_index_changed() {
        let old = [
            AddonListItem::Heading,
            addon("a", 0),
            addon("b", 1),
            addon("c", 2),
        ];
        let new = [AddonListItem::Heading, addon("a", 0), addon("c", 1)];
        assert_eq!(anchor(&old, &new, 3), Some((2, true)));
    }

    #[test]
    fn anchor_moves_to_the_next_row_when_the_top_row_is_gone() {
        let old = [
            AddonListItem::Heading,
            addon("a", 0),
            addon("b", 1),
            addon("c", 2),
        ];
        let new = [AddonListItem::Heading, addon("a", 0), addon("c", 1)];
        assert_eq!(anchor(&old, &new, 2), Some((2, false)));
    }

    #[test]
    fn shown_addons_are_the_addon_rows_in_list_order() {
        let folder = |open: bool, members: &[&str]| AddonListItem::Folder {
            key: Key::Own("f1".to_owned()),
            at: 1,
            count: members.len(),
            on: 0,
            open,
            members: members.iter().map(|m| (*m).to_owned()).collect(),
        };
        let items = [
            AddonListItem::Heading,
            addon("a", 0),
            AddonListItem::Detail("a".to_owned()),
            folder(false, &["b", "c"]),
            folder(true, &["d"]),
            addon("d", 3),
            addon("e", 4),
            AddonListItem::End,
            AddonListItem::BrokenHeading,
            AddonListItem::Broken(0),
        ];
        assert_eq!(shown_addons(&items), ["a", "d", "e"]);
    }

    #[test]
    fn anchor_is_none_without_old_rows() {
        assert_eq!(anchor(&[], &[AddonListItem::Heading], 0), None);
    }

    fn at(item_ix: usize, offset: f32) -> ListOffset {
        ListOffset {
            item_ix,
            offset_in_item: px(offset),
        }
    }

    #[test]
    fn back_from_an_inline_panel_returns_the_list_to_where_it_was_when_the_panel_opened() {
        let items = [
            AddonListItem::Heading,
            addon("a", 0),
            addon("b", 1),
            AddonListItem::Detail("b".to_owned()),
            addon("c", 2),
        ];
        let row = row_of(&items, "b").unwrap();
        assert_eq!(row, 2);
        let opened = ("b".to_owned(), at(1, 12.));
        assert_eq!(
            back_offset(Some(&opened), "b", row, at(3, 900.)),
            Some(at(1, 12.))
        );
        assert_eq!(back_offset(Some(&opened), "b", row, at(1, 12.)), Some(at(1, 12.)));
    }

    #[test]
    fn back_without_a_saved_scroll_shows_the_row_once_it_is_above_the_list() {
        let opened = ("a".to_owned(), at(0, 0.));
        assert_eq!(back_offset(Some(&opened), "b", 2, at(3, 400.)), Some(at(2, 0.)));
        assert_eq!(back_offset(None, "b", 2, at(3, 0.)), Some(at(2, 0.)));
        assert_eq!(back_offset(None, "b", 2, at(2, 30.)), None);
        assert_eq!(back_offset(None, "b", 2, at(0, 0.)), None);
    }

    #[test]
    fn a_saved_scroll_below_the_row_is_not_used() {
        let opened = ("b".to_owned(), at(4, 0.));
        assert_eq!(back_offset(Some(&opened), "b", 2, at(1, 0.)), None);
        assert_eq!(row_of(&[AddonListItem::Heading], "b"), None);
    }

    fn report(profile: &str) -> Report {
        Report {
            profile: profile.to_owned(),
            ..Report::default()
        }
    }

    #[test]
    fn a_conflict_check_runs_once_at_a_time_and_never_while_blocked() {
        let mut c = Conflicts::default();
        assert!(!c.begin(true));
        assert!(!c.checking);
        assert!(c.begin(false));
        assert!(!c.begin(false));
        c.take("Main", Ok(report("Main")));
        assert!(!c.checking);
        assert!(c.begin(false));
    }

    #[test]
    fn a_check_of_the_active_profile_keeps_its_report() {
        let mut c = Conflicts::default();
        c.begin(false);
        c.take("Main", Ok(report("Main")));
        assert_eq!(c.report.as_ref().map(|r| r.profile.as_str()), Some("Main"));
    }

    #[test]
    fn a_check_finishing_after_a_profile_switch_leaves_the_report_alone() {
        let mut c = Conflicts {
            report: Some(report("Other")),
            checking: true,
        };
        c.take("Other", Ok(report("Main")));
        assert_eq!(c.report.as_ref().map(|r| r.profile.as_str()), Some("Other"));
        assert!(!c.checking);
    }

    #[test]
    fn a_failed_check_ends_and_keeps_the_last_report() {
        let mut c = Conflicts {
            report: Some(report("Main")),
            checking: true,
        };
        c.take("Main", Err("Locate F1 25 first.".into()));
        assert!(!c.checking);
        assert!(c.report.is_some());
    }

    #[test]
    fn picking_a_state_replaces_the_one_chosen_and_keeps_other_groups() {
        let mut f = BTreeSet::from([Facet::State(State::On), Facet::Source(Source::Installed)]);
        pick(&mut f, Group::State, Some(Facet::State(State::Update)));
        assert_eq!(chosen(&f, Group::State), [Facet::State(State::Update)]);
        assert_eq!(chosen(&f, Group::Source), [Facet::Source(Source::Installed)]);
        pick(&mut f, Group::State, None);
        assert!(chosen(&f, Group::State).is_empty());
        assert_eq!(f.len(), 1);
    }

    #[test]
    fn a_pick_from_another_group_chooses_nothing() {
        let mut f = BTreeSet::from([Facet::State(State::Off)]);
        pick(&mut f, Group::State, Some(Facet::Conflicts));
        assert!(f.is_empty());
    }

    #[test]
    fn several_categories_collapse_to_the_one_picked() {
        let mut f = BTreeSet::from([Facet::Category(None), Facet::Conflicts]);
        flip(&mut f, Facet::Category(Some(swofty_core::manifest::Category::Ai)));
        assert_eq!(chosen(&f, Group::Category).len(), 2);
        pick(&mut f, Group::Category, Some(Facet::Category(None)));
        assert_eq!(chosen(&f, Group::Category), [Facet::Category(None)]);
        flip(&mut f, Facet::Conflicts);
        assert!(chosen(&f, Group::Conflicts).is_empty());
    }

    #[test]
    fn sorting_orders_by_name_author_or_on_and_keeps_load_order_on_ties() {
        let addons = [
            ("Zebra", "amy", false),
            ("apple", "Zed", true),
            ("Mango", "amy", true),
        ];
        let order = |sort: Sort| {
            let mut v = addons.to_vec();
            v.sort_by_cached_key(|(n, a, on)| sort_key(sort, n, a, *on));
            v.into_iter().map(|(n, _, _)| n).collect::<Vec<_>>()
        };
        assert_eq!(order(Sort::LoadOrder), ["Zebra", "apple", "Mango"]);
        assert_eq!(order(Sort::Name), ["apple", "Mango", "Zebra"]);
        assert_eq!(order(Sort::Author), ["Mango", "Zebra", "apple"]);
        assert_eq!(order(Sort::OnFirst), ["apple", "Mango", "Zebra"]);
    }
}

impl AddonsPage {
    pub(crate) fn speed_list(&self) -> ListState {
        self.scroll.clone()
    }
}
