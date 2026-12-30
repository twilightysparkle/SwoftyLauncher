use gpui_kit::*;
use swofty_core::catalog::Addon;
use swofty_core::catalog::Subcategory;
use swofty_core::catalog::search::Query;
use swofty_core::game::GameId;
use swofty_core::manifest::{Category, Platform};
use swofty_core::updates::release::current_version;
use swofty_i18n::tr;

use crate::services::library::Type;
use crate::shell::Shell;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Sort {
    Match,
    Stars,
    Downloads,
    Trending,
    Updated,
    Newest,
    Name,
}

impl Sort {
    pub(super) const ALL: [Sort; 7] = [
        Self::Match,
        Self::Stars,
        Self::Downloads,
        Self::Trending,
        Self::Updated,
        Self::Newest,
        Self::Name,
    ];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Match => tr("Best match"),
            Self::Stars => tr("Most stars"),
            Self::Downloads => tr("Most downloads"),
            Self::Trending => tr("Trending"),
            Self::Updated => tr("Recently updated"),
            Self::Newest => tr("Newest"),
            Self::Name => tr("Name A–Z"),
        }
    }

    /// The word the Sort pill shows.
    pub(super) fn short(self) -> &'static str {
        match self {
            Self::Match => tr("Best match"),
            Self::Stars => tr("Stars"),
            Self::Downloads => tr("Popular"),
            Self::Trending => tr("Trending"),
            Self::Updated => tr("Updated"),
            Self::Newest => tr("New"),
            Self::Name => tr("A–Z"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum Want {
    Installed,
    NotInstalled,
    Update,
    Starred,
    Works,
}

impl Want {
    pub(super) const ALL: [Want; 5] = [
        Self::Installed,
        Self::NotInstalled,
        Self::Update,
        Self::Starred,
        Self::Works,
    ];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Installed => tr("Installed"),
            Self::NotInstalled => tr("Not installed"),
            Self::Update => tr("Update available"),
            Self::Starred => tr("Starred by you"),
            Self::Works => tr("Works with this launcher"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum Where {
    Steam,
    Ea,
    NotTested,
}

impl Where {
    pub(super) const ALL: [Where; 3] = [Self::Steam, Self::Ea, Self::NotTested];

    /// The platforms `game`'s addons are tested on, then not tested.
    pub(super) fn offered(game: GameId) -> Vec<Where> {
        let platforms = swofty_core::games::def(game).discover.platforms;
        if platforms.is_empty() {
            return Vec::new();
        }
        Self::ALL
            .into_iter()
            .filter(|w| *w == Self::NotTested || platforms.iter().any(|p| Self::of(*p) == *w))
            .collect()
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Steam => tr("Steam"),
            Self::Ea => tr("EA"),
            Self::NotTested => tr("Not tested"),
        }
    }

    pub(super) fn of(platform: Platform) -> Self {
        match platform {
            Platform::Steam => Self::Steam,
            Platform::Ea => Self::Ea,
        }
    }

    pub(super) fn tags(platforms: &[Platform]) -> Vec<Where> {
        if platforms.is_empty() {
            vec![Self::NotTested]
        } else {
            platforms.iter().copied().map(Self::of).collect()
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Group {
    Category,
    Subcategory,
    Type,
    State,
    Platform,
    Author,
    Code,
    Coop,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum Facet {
    Type(Type),
    State(Want),
    Platform(Where),
    Author {
        id: String,
        name: String,
    },
    /// The addons that work in career rooms, offered to an account that plays them.
    Coop,
}

impl Facet {
    pub(super) fn group(&self) -> Group {
        match self {
            Self::Type(_) => Group::Type,
            Self::State(_) => Group::State,
            Self::Platform(_) => Group::Platform,
            Self::Author { .. } => Group::Author,
            Self::Coop => Group::Coop,
        }
    }

    pub(super) fn label(&self) -> String {
        match self {
            Self::Type(t) => t.label().to_owned(),
            Self::State(w) => w.label().to_owned(),
            Self::Platform(w) => w.label().to_owned(),
            Self::Author { name, .. } => name.clone(),
            Self::Coop => tr("Works in Co-op").to_owned(),
        }
    }
}

/// A category bar tab: all addons, one category, or none of them.
pub(super) type Tab = Option<Option<Category>>;

pub(super) fn tab_label(tab: Tab) -> &'static str {
    match tab {
        None => tr("All"),
        Some(Some(c)) => c.label(),
        Some(None) => tr("Other"),
    }
}

pub(super) fn sub_label(sub: Subcategory) -> &'static str {
    match sub {
        Subcategory::Liveries => tr("Liveries"),
        Subcategory::TeamPacks => tr("Team packs"),
        Subcategory::DriverPacks => tr("Driver packs"),
        Subcategory::MyTeam => tr("My Team"),
        Subcategory::HandlingSounds => tr("Handling, physics and sounds"),
        Subcategory::ModelsParts => tr("Car models and parts"),
        Subcategory::Misc => tr("Misc"),
    }
}

pub(super) const CARS: Tab = Some(Some(Category::Cars));

/// The subcategories the catalog lists an addon in, each with how many; none from a server that doesn't say.
pub(super) fn sub_counts(addons: &[Addon]) -> Vec<(Subcategory, usize)> {
    Subcategory::ALL
        .into_iter()
        .map(|s| {
            (
                s,
                addons.iter().filter(|a| a.subcategories().contains(&s)).count(),
            )
        })
        .filter(|(_, n)| *n > 0)
        .collect()
}

/// Whether the category and the subcategory chosen keep `a`. A count of either leaves both out.
pub(super) fn shelf_passes(a: &Addon, tab: Tab, sub: Option<Subcategory>, except: Option<Group>) -> bool {
    matches!(except, Some(Group::Category | Group::Subcategory))
        || (tab.is_none_or(|t| a.category() == t) && sub.is_none_or(|s| a.subcategories().contains(&s)))
}

/// The categories `game`'s addons can have, Other last, each only while the catalog lists an addon in it; the whole
/// list while the catalog is not loaded.
pub(super) fn shelves(game: GameId, addons: &[Addon]) -> Vec<Tab> {
    swofty_core::games::def(game)
        .discover
        .categories
        .iter()
        .map(|c| Some(*c))
        .chain([None])
        .filter(|c| addons.is_empty() || addons.iter().any(|a| a.category() == *c))
        .map(Some)
        .collect()
}

/// Whether the author filter for `id` keeps `a`: any of its publishers counts.
pub(super) fn by_author(a: &Addon, id: &str) -> bool {
    a.published_by(id)
}

impl Shell {
    pub(super) fn catalog_facet(&self, a: &Addon, f: &Facet) -> bool {
        match f {
            Facet::Type(t) => a.kind_labels().contains(&t.label()),
            Facet::State(Want::Installed) => self.installed_version(&a.id).is_some(),
            Facet::State(Want::NotInstalled) => self.installed_version(&a.id).is_none(),
            Facet::State(Want::Update) => self.catalog_update(&a.id).is_some(),
            Facet::State(Want::Starred) => self.browser.stars.has(&a.id),
            Facet::State(Want::Works) => a.offered(&current_version()).is_some(),
            Facet::Platform(w) => Where::tags(a.platforms()).contains(w),
            Facet::Author { id, .. } => by_author(a, id),
            Facet::Coop => self.browser.coop_fit(a),
        }
    }

    pub(super) fn catalog_passes(&self, a: &Addon, matched: bool, except: Option<Group>) -> bool {
        let b = &self.browser;
        matched
            && shelf_passes(a, b.tab, b.sub, except)
            && (except == Some(Group::Code) || !(b.hide_code && a.native(&current_version())))
            && [
                Group::Type,
                Group::State,
                Group::Platform,
                Group::Author,
                Group::Coop,
            ]
            .into_iter()
            .filter(|g| Some(*g) != except)
            .all(|g| {
                let mut chosen = b.facets.iter().filter(|f| f.group() == g).peekable();
                chosen.peek().is_none() || chosen.any(|f| self.catalog_facet(a, f))
            })
    }

    pub(super) fn sort_now(&self, query: &Query) -> Sort {
        if query.is_empty() {
            self.browser.section.map_or(self.browser.sort, |s| s.sort())
        } else {
            self.browser.search_sort.unwrap_or(Sort::Match)
        }
    }

    pub(super) fn set_sort(&mut self, sort: Sort, cx: &mut Context<Self>) {
        let searching = !super::finder::search_query(&self.browser.finder.text(cx)).is_empty();
        if searching {
            self.browser.search_sort = Some(sort);
        } else {
            self.browser.sort = sort;
            self.browser.section = None;
        }
        cx.notify();
    }

    pub(super) fn clear_filters(&mut self, cx: &mut Context<Self>) {
        let b = &mut self.browser;
        b.facets.clear();
        b.hide_code = false;
        b.search_sort = None;
        b.clear_search(cx);
        cx.notify();
    }

    pub(super) fn shelve(&mut self, tab: Tab, cx: &mut Context<Self>) {
        let b = &mut self.browser;
        if b.landing || b.section.is_some() || b.tab != tab {
            b.smooth.cancel();
            b.scroll.set_offset(Point::default());
            b.grid_scroll.scroll_to(ListOffset::default());
        }
        b.landing = tab.is_none();
        b.section = None;
        if b.tab != tab {
            b.sub = None;
        }
        b.tab = tab;
        cx.notify();
    }

    /// The Cars category narrowed to `sub`, or all of it.
    pub(super) fn shelve_sub(&mut self, sub: Option<Subcategory>, cx: &mut Context<Self>) {
        self.shelve(CARS, cx);
        self.browser.sub = sub;
    }

    /// Every addon in the order of the landing row `strip`, under its title.
    pub(super) fn open_strip(&mut self, strip: super::featured::Strip, cx: &mut Context<Self>) {
        if let super::featured::Strip::Category(tab) = strip {
            self.shelve(tab, cx);
            return;
        }
        self.shelve(None, cx);
        self.browser.landing = false;
        self.browser.section = Some(strip);
    }

    pub(crate) fn show_shader_addons(&mut self, cx: &mut Context<Self>) {
        self.shelve(Some(Some(Category::Shaders)), cx);
    }

    /// Whether the Addon Browser marks and filters the addons that work in career rooms: F1 25's, for an account
    /// that plays them.
    pub(super) fn coop_shown(&self) -> bool {
        self.browser.game == swofty_core::game::GameId::F1_25 && self.nav_coop()
    }

    /// Opens the Addon Browser's grid on the addons that work in career rooms, with no other filter.
    pub(crate) fn show_coop_addons(&mut self, cx: &mut Context<Self>) {
        self.open_page(crate::shell::Page::Browser, cx);
        self.browser.trail = Default::default();
        self.clear_filters(cx);
        self.shelve(None, cx);
        if self.coop_shown() {
            self.browser.facets.insert(Facet::Coop);
        }
        cx.notify();
    }
}
