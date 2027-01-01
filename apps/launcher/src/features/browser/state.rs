use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::Arc;
use std::time::{Instant, SystemTime};

use crate::shell::notices::Notification;
use gpui_kit::*;
use swofty_core::catalog::publishers::{self, Creator, Profile};
use swofty_core::catalog::stars::Stars;
use swofty_core::catalog::{self, Addon, Trouble, Update};
use swofty_core::online::multiplayer::client::RoomListing;
use swofty_i18n::{tr, trf, trn};

use super::authors::Trail;
use super::pictures::Pictures;
use super::*;
use crate::services::library::Library;
use crate::shell::Shell;
use crate::shell::host::{Host, Hosted};
use crate::ui::scale::px;
use swofty_core::game_folder::busy::Busy;
use swofty_core::store::Store;

/// Where `game`'s catalog is listed and saved: its own store's feed, or F1 25's.
pub(crate) fn feed_of(root: &Path, game: swofty_core::game::GameId) -> catalog::Feed {
    match swofty_core::games::def(game).addons {
        Some(shelf) => shelf.feed(root),
        None => catalog::Feed::f1_25(root),
    }
}

pub(crate) struct Browser {
    /// The game whose catalog this is.
    pub(crate) game: swofty_core::game::GameId,
    pub(super) source: catalog::Feed,
    pub(crate) addons: Vec<Addon>,
    pub(crate) updates: Vec<Update>,
    /// What the registry says about the installed versions the catalog doesn't list.
    pub(crate) withdrawn: catalog::withdrawn::Checks,
    pub(crate) toasts: Vec<Notification>,
    pub(super) icons: HashMap<String, Arc<Image>>,
    pub(super) finder: crate::ui::token_search::TokenSearch,
    /// The search over Mod Packs, which starts a new one in the addons.
    pub(super) pack_finder: crate::ui::token_search::TokenSearch,
    pub(crate) window: AnyWindowHandle,
    pub(super) trail: Trail,
    pub(crate) scroll: ScrollHandle,
    pub(super) grid_scroll: ListState,
    pub(super) grid_cache: Option<GridCache>,
    /// What the grid listed when it was last drawn.
    pub(super) content: Option<Content>,
    pub(super) catalog_revision: u64,
    pub(super) grid_epoch: u64,
    pub(super) grid_changed: Option<Instant>,
    pub(super) facet_counts: RefCell<HashMap<Facet, usize>>,
    pub(super) needs_cache: RefCell<HashMap<String, AddonNeeds>>,
    pub(super) grid_layout: (Arc<[usize]>, usize, Arc<[Head]>, u32),
    pub(crate) smooth: crate::ui::scroll::SmoothScroll,
    pub(super) details: HashMap<String, Addon>,
    pub(super) loading: BTreeSet<String>,
    pub(super) asked: HashSet<String>,
    pub(super) history: HashSet<String>,
    pub(super) working: HashMap<String, Job>,
    pub(super) queue: crate::services::download_queue::Queue<Request>,
    pub(super) failed: HashMap<String, String>,
    pub(super) refused: BTreeSet<String>,
    pub(super) batch: Option<Batch>,
    pub(super) held: BTreeMap<String, (semver::Version, String)>,
    /// The version of each addon the play bar doesn't offer ([`catalog::source::skipped`]).
    pub(crate) skipped: BTreeMap<String, semver::Version>,
    pub(super) ticking: bool,
    pub(super) stars: Stars,
    pub(super) sort: Sort,
    pub(super) search_sort: Option<Sort>,
    pub(super) landing: bool,
    /// The landing row whose whole list shows, after its See all.
    pub(super) section: Option<super::featured::Strip>,
    pub(super) tab: Tab,
    /// The part of `tab` chosen: only ever set while `tab` is Cars.
    pub(super) sub: Option<swofty_core::catalog::Subcategory>,
    pub(super) facets: BTreeSet<Facet>,
    pub(super) hide_code: bool,
    pub(super) activity_open: bool,
    /// The tab an addon's page shows.
    pub(crate) detail_tab: DetailTab,
    /// Whether the addon page's long description is shown in full.
    pub(super) about_open: bool,
    /// Where each of the landing's sideways rows is scrolled to; the featured row is `None`.
    pub(super) rails: HashMap<Option<super::featured::Strip>, crate::ui::carousel::Carousel>,
    pub(super) beta_rail: crate::ui::carousel::Carousel,
    pub(super) showcase: super::showcase::Showcase,
    /// The Comments tab's thread.
    pub(crate) comments: crate::features::comments::Comments,
    pub(super) creators: Vec<Creator>,
    pub(super) profiles: HashMap<String, Profile>,
    pub(super) profile_loading: BTreeSet<String>,
    pub(super) profile_failed: HashMap<String, String>,
    pub(super) author_sort: Sort,
    pub(crate) avatars: HashMap<String, Arc<Image>>,
    pub(super) media: HashMap<String, Arc<Image>>,
    pub(super) media_pick: HashMap<String, usize>,
    pub(super) _focus: Subscription,
    pub(super) feed: Feed,
    pub(super) rooms: Rooms,
}

/// The career rooms' part of F1 25's catalog, for an account that plays them. The addons only career rooms list are
/// in [`Browser::addons`], with `coop_only`.
#[derive(Default)]
pub(crate) struct Rooms {
    /// The sign-in the room server was last asked with.
    pub(super) token: Option<String>,
    /// The Addon Browser's addons the room server marks for career rooms.
    pub(super) marked: BTreeSet<String>,
}

impl Browser {
    pub(super) fn grid_fresh(&self) -> bool {
        self.grid_changed
            .is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(600))
    }

    pub(crate) fn new(
        root: &Path,
        game: swofty_core::game::GameId,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) -> Self {
        let finder = super::finder::new_search(window, cx);
        let pack_finder = super::finder::new_pack_search(window, cx);
        let focus = cx.observe_window_activation(window, |shell: &mut Shell, window, cx| {
            if window.is_window_active() {
                Browser::refresh_if_stale(shell, STALE, cx);
            }
        });
        let showcase = super::showcase::Showcase::new(root, game, window, cx);
        let source = feed_of(root, game);
        let cached = source.cached();
        let feed = Feed {
            saved: cached.is_some(),
            fetched_at: cached.as_ref().and_then(|_| source.cached_at()),
            ..Feed::default()
        };
        Self {
            game,
            source,
            addons: cached.unwrap_or_default(),
            updates: Vec::new(),
            withdrawn: catalog::withdrawn::Checks::load(root),
            toasts: Vec::new(),
            icons: HashMap::new(),
            finder,
            pack_finder,
            window: window.window_handle(),
            trail: Trail::default(),
            scroll: ScrollHandle::new(),
            grid_scroll: ListState::new(0, ListAlignment::Top, px(200.)),
            content: None,
            grid_layout: Default::default(),
            grid_cache: None,
            catalog_revision: 0,
            grid_epoch: 0,
            grid_changed: None,
            facet_counts: RefCell::default(),
            needs_cache: RefCell::default(),
            smooth: Default::default(),
            details: HashMap::new(),
            loading: BTreeSet::new(),
            asked: HashSet::new(),
            history: HashSet::new(),
            working: HashMap::new(),
            queue: {
                let mut queue = crate::services::download_queue::Queue::default();
                queue.set_limit(swofty_core::store::Store::new(root).config().download_jobs());
                queue
            },
            failed: HashMap::new(),
            refused: BTreeSet::new(),
            batch: None,
            held: BTreeMap::new(),
            skipped: catalog::source::skipped(root),
            ticking: false,
            stars: Stars::load(root),
            sort: Sort::Stars,
            search_sort: None,
            landing: true,
            section: None,
            tab: None,
            sub: None,
            facets: BTreeSet::new(),
            hide_code: false,
            activity_open: false,
            detail_tab: DetailTab::Overview,
            about_open: false,
            rails: HashMap::new(),
            showcase,
            comments: crate::features::comments::Comments::new(window, cx),
            creators: publishers::cached(root).unwrap_or_default(),
            profiles: HashMap::new(),
            profile_loading: BTreeSet::new(),
            profile_failed: HashMap::new(),
            author_sort: Sort::Stars,
            avatars: HashMap::new(),
            media: HashMap::new(),
            media_pick: HashMap::new(),
            _focus: focus,
            feed,
            rooms: Rooms::default(),
            beta_rail: Default::default(),
        }
    }

    pub(super) fn on_landing(&self, searching: bool) -> bool {
        self.typed() && self.landing && self.tab.is_none() && !searching && self.facets.is_empty()
    }

    /// Whether the game's addons have categories and tested platforms, which the landing, the filters and the cards
    /// show; a game whose every addon is code has none of them.
    pub(super) fn typed(&self) -> bool {
        !swofty_core::games::def(self.game).discover.categories.is_empty()
    }

    pub(super) fn has_platforms(&self) -> bool {
        !swofty_core::games::def(self.game).discover.platforms.is_empty()
    }

    pub(super) fn runs_code(&self) -> bool {
        swofty_core::games::def(self.game).discover.code
    }

    pub(super) fn shelves(&self) -> Vec<Tab> {
        super::filters::shelves(self.game, &self.addons)
    }

    /// Old responses must not land in another game or in a newer visit to this game.
    pub(crate) fn leave_game(&mut self) {
        self.feed.leave_game();
        self.showcase.left_game();
        self.loading.clear();
        self.profile_loading.clear();
        self.asked.clear();
    }

    /// An install must finish against the library that started it. Reads can be abandoned.
    pub(crate) fn busy(&self) -> bool {
        !self.working.is_empty()
            || self.batch.is_some()
            || self.queue.jobs().iter().any(|j| {
                matches!(
                    j.state,
                    crate::services::download_queue::State::Queued
                        | crate::services::download_queue::State::Active
                )
            })
    }

    /// Whether an install of `id` is queued or running.
    pub(crate) fn installing(&self, id: &str) -> bool {
        self.working.contains_key(id)
            || self.queue.jobs().iter().any(|j| {
                j.id == id
                    && matches!(
                        j.state,
                        crate::services::download_queue::State::Queued
                            | crate::services::download_queue::State::Active
                    )
            })
    }

    pub(crate) fn stale(&self) -> bool {
        self.stale_after(STALE)
    }

    pub(super) fn stale_after(&self, limit: std::time::Duration) -> bool {
        !self.feed.fetching && self.feed.checked.is_none_or(|t| t.elapsed() >= limit)
    }

    /// The count line under Discover's title: how many addons the registry lists, or how many of them the filters
    /// show. A refresh that fails says nothing while there is a catalog to show.
    pub(super) fn subtitle(&self, shown: Option<usize>) -> String {
        let base = catalog::base_url();
        let host = host(&base);
        let count = self.addons.len();
        let addons = trn(count, "{count} addon", "{count} addons");
        if self.feed.fetching && self.feed.fetched_at.is_none() {
            return trf!("Checking {host}…", host = host);
        }
        if count == 0 && self.feed.trouble.is_some() && !self.feed.saved {
            return tr("Offline · no addons saved yet").to_owned();
        }
        match shown {
            Some(n) => trf!("{shown} of {addons}", shown = n, addons = addons),
            None => trf!("{addons} from {host}", addons = addons, host = host),
        }
    }

    pub(crate) fn has(&self, id: &str) -> bool {
        self.find(id).is_some()
    }

    pub(crate) fn find(&self, id: &str) -> Option<&Addon> {
        self.addons.iter().find(|a| a.id == id)
    }

    /// Whether `a` works in career rooms: one only they list, one whose version says so, or one the room server
    /// marks.
    pub(super) fn coop_fit(&self, a: &Addon) -> bool {
        a.coop_only
            || self.rooms.marked.contains(&a.id)
            || a.coop(&swofty_core::updates::release::current_version())
    }

    /// Whether the room server is asked about the signed-in `token`: F1 25's catalog, for an account that plays
    /// career rooms.
    pub(super) fn rooms_token(&self, token: Option<&str>) -> Option<String> {
        token
            .filter(|_| self.game == swofty_core::game::GameId::F1_25)
            .map(str::to_owned)
    }

    /// Follows the signed-in account: true when the room server should be asked now, because the account plays
    /// career rooms and wasn't asked about yet. Without one, what the room server listed goes.
    pub(crate) fn follow_rooms(&mut self, token: Option<&str>) -> bool {
        let token = self.rooms_token(token);
        if token.is_none() {
            self.forget_rooms();
            return false;
        }
        token != self.rooms.token
    }

    fn forget_rooms(&mut self) {
        let held = self.addons.len();
        self.addons.retain(|a| !a.coop_only);
        if held == self.addons.len() && self.rooms.marked.is_empty() && self.rooms.token.is_none() {
            return;
        }
        self.rooms = Rooms::default();
        self.facets.remove(&Facet::Coop);
        self.catalog_revision = self.catalog_revision.wrapping_add(1);
    }

    /// Takes the room server's answer: `None` when it wasn't asked. A list that didn't read keeps the addons it
    /// listed last time.
    pub(super) fn take_rooms(
        &mut self,
        root: &Path,
        held: Vec<Addon>,
        listed: Option<std::result::Result<RoomListing, String>>,
    ) {
        let room = match listed {
            None => {
                self.rooms.marked.clear();
                Vec::new()
            }
            Some(Ok(listed)) => {
                let (n, m) = (listed.addons.len(), listed.marked.len());
                catalog::log(root, &format!("ok fetched {n} career room addons, {m} marked"));
                self.rooms.marked = listed.marked;
                listed.addons
            }
            Some(Err(e)) => {
                catalog::log(root, &format!("failed to fetch the career room addons: {e}"));
                held
            }
        };
        with_room_addons(&mut self.addons, room);
    }

    /// Whether `id` is downloading or waiting in the queue.
    pub(crate) fn pending(&self, id: &str) -> bool {
        self.working.contains_key(id)
            || self.queue.jobs().iter().any(|job| {
                job.id == id
                    && matches!(
                        job.state,
                        crate::services::download_queue::State::Queued
                            | crate::services::download_queue::State::Active
                    )
            })
    }

    pub(crate) fn failure(&self, id: &str) -> Option<&String> {
        self.failed.get(id)
    }

    pub(super) fn stars_of(&self, a: &Addon) -> u64 {
        self.stars.count(&a.id, a.stars)
    }

    pub(super) fn clear_search(&self, cx: &mut App) {
        let (input, window) = (self.finder.input.clone(), self.window);
        cx.defer(move |cx| {
            window
                .update(cx, |_, window, cx| {
                    input.update(cx, |s, cx| s.set_value("", window, cx))
                })
                .ok();
        });
    }
}

/// `addons` with `room` in place of the addons only career rooms listed before. One the catalog lists anyway stays
/// the catalog's.
pub(super) fn with_room_addons(addons: &mut Vec<Addon>, room: Vec<Addon>) {
    addons.retain(|a| !a.coop_only);
    for mut a in room {
        if !addons.iter().any(|o| o.id == a.id) {
            a.coop_only = true;
            addons.push(a);
        }
    }
}

/// What fetching the catalog and syncing stars is doing, and what they did.
#[derive(Default)]
pub(crate) struct Feed {
    pub(super) visit: Arc<()>,
    pub(super) fetching: bool,
    /// Something changed while a fetch was under way, so another follows it.
    pub(super) fetch_again: bool,
    /// The catalog's pictures while they are being loaded.
    pub(super) pictures: Option<Arc<Pictures<Arc<Image>>>>,
    pub(super) checked: Option<Instant>,
    pub(super) fetched_at: Option<SystemTime>,
    pub(super) live: bool,
    pub(super) saved: bool,
    pub(super) trouble: Option<Trouble>,
    pub(super) syncing: bool,
    pub(super) sync_again: bool,
    pub(super) star_gen: u64,
    pub(super) activity: VecDeque<Activity>,
}

impl Feed {
    pub(super) fn visit(&self) -> Arc<()> {
        self.visit.clone()
    }

    pub(super) fn current(&self, visit: &Arc<()>) -> bool {
        Arc::ptr_eq(&self.visit, visit)
    }

    pub(super) fn leave_game(&mut self) {
        self.visit = Arc::default();
        self.fetching = false;
        self.fetch_again = false;
        self.close_pictures();
        self.syncing = false;
        self.sync_again = false;
        self.checked = None;
    }

    pub(super) fn begin_fetch(&mut self) -> bool {
        !std::mem::replace(&mut self.fetching, true)
    }

    pub(super) fn close_pictures(&mut self) {
        if let Some(pictures) = self.pictures.take() {
            pictures.close();
        }
    }

    /// Asks for a list newer than now: true to fetch it now, else it is fetched after the one under way.
    pub(super) fn want_fetch(&mut self) -> bool {
        self.fetch_again |= self.fetching;
        !self.fetching
    }

    pub(super) fn take_again(&mut self) -> bool {
        std::mem::take(&mut self.fetch_again)
    }

    pub(super) fn fetched(&mut self, trouble: Option<Trouble>, listed: bool) {
        self.fetching = false;
        self.checked = Some(Instant::now());
        self.trouble = trouble;
        if listed {
            self.live = true;
            self.saved = true;
            self.fetched_at = Some(SystemTime::now());
        }
    }

    pub(super) fn begin_sync(&mut self) -> bool {
        if self.syncing {
            self.sync_again = true;
            return false;
        }
        self.syncing = true;
        true
    }

    pub(super) fn synced(&mut self) -> bool {
        self.syncing = false;
        std::mem::take(&mut self.sync_again)
    }

    pub(super) fn next_star(&mut self) -> u64 {
        self.star_gen += 1;
        self.star_gen
    }

    pub(super) fn settled(&self, ticket: u64) -> bool {
        self.star_gen == ticket
    }

    pub(super) fn note(&mut self, activity: Activity) {
        self.activity.push_front(activity);
        self.activity.truncate(ACTIVITY_KEPT);
    }
}

pub(crate) struct BrowserNeeds<'a> {
    pub(crate) store: &'a Store,
    pub(crate) library: &'a Library,
    /// The data folder is moving; nothing fetches or installs until it is done.
    pub(crate) locked: bool,
    /// The game folder build running now, which holds the addons it builds.
    pub(crate) building: Option<&'a Busy>,
    /// The name of the game on screen while it plays its addons from the store ([`Shell::playing_in_place`]): no
    /// installed addon is replaced until it closes.
    pub(crate) playing_in_place: Option<&'static str>,
    /// The sign-in of an account that plays career rooms.
    pub(crate) room_token: Option<&'a str>,
    /// The player isn't looking at the launcher ([`Shell::away`]).
    pub(crate) away: bool,
}

pub(crate) enum BrowserChange {
    /// An install finished or failed, so the installed addons changed on disk.
    Installed,
    /// An addon installed outside an update batch: its notice offers to turn it on.
    TurnOn { id: String, note: Notification },
    /// A catalog fetch finished (successfully or with an error) and updates were synced.
    CatalogFetched,
}

impl Hosted for Browser {
    type Needs<'a> = BrowserNeeds<'a>;
    type Change = BrowserChange;
}

impl Host<Browser> for Shell {
    fn split(&mut self) -> (&mut Browser, BrowserNeeds<'_>) {
        let locked = self.data_move_locked();
        let playing_in_place = self.playing_in_place();
        let away = self.away();
        let library = match self.games.side() {
            Some(side) => &side.library,
            None => &self.library,
        };
        (
            &mut self.browser,
            BrowserNeeds {
                store: &self.store,
                library,
                locked,
                building: self.game.build.as_ref(),
                playing_in_place,
                room_token: self
                    .account
                    .session
                    .as_ref()
                    .filter(|s| s.coop)
                    .map(|s| s.token.as_str()),
                away,
            },
        )
    }

    fn changed(&mut self, change: BrowserChange, cx: &mut Context<Self>) {
        match change {
            BrowserChange::Installed if self.games.side().is_some() => self.reload_side(cx),
            BrowserChange::Installed => {
                self.reload(cx);
                self.turn_on_arrived_pack_addons(cx);
            }
            BrowserChange::TurnOn { .. } if self.games.side().is_some() => {}
            BrowserChange::TurnOn { id, note } => {
                let shell = cx.entity().downgrade();
                let note = note.action(tr("Turn on"), move |window, cx| {
                    shell
                        .update(cx, |s, cx| s.set_addon_enabled(&id, true, window, cx))
                        .ok();
                });
                self.browser.toasts.push(note);
            }
            BrowserChange::CatalogFetched => self.finish_addon_update_recheck(),
        }
    }
}
