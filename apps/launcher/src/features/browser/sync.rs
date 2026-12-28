use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use gpui_kit::*;
use swofty_core::catalog::publishers::{self, Creator};
use swofty_core::catalog::stars::{self};
use swofty_core::catalog::withdrawn;
use swofty_core::catalog::{self, Addon, Trouble, Update};
use swofty_core::online::multiplayer::client::{self, RoomListing};
use swofty_core::online::multiplayer::types::CareerKind;
use swofty_core::online::server::pool::spread;
use swofty_core::updates::release::current_version;
use swofty_i18n::{tr, trf, trn};

use super::authors::View;
use super::*;
use crate::services::library::{Library, Source};
use crate::shell::Shell;
use crate::shell::host::Host;

pub(super) struct Fetched {
    pub(super) addons: Option<Vec<Addon>>,
    pub(super) error: Option<Trouble>,
    pub(super) creators: std::result::Result<Vec<Creator>, Trouble>,
    /// The room server's list, when the account plays career rooms.
    pub(super) rooms: Option<std::result::Result<RoomListing, String>>,
}

pub(crate) fn images<'a>(
    dir: &Path,
    urls: impl IntoIterator<Item = &'a String>,
    known: &BTreeSet<String>,
) -> Vec<(String, Arc<Image>)> {
    let mut wanted: Vec<&String> = urls
        .into_iter()
        .filter(|url| web_url(url) && !known.contains(*url))
        .collect();
    wanted.sort();
    wanted.dedup();
    wanted
        .into_iter()
        .filter_map(|url| crate::features::news::image(dir, url).map(|i| (url.clone(), i)))
        .collect()
}

/// What the Addon Browser shows of the room server's list: not an addon a kind of career brings along by itself,
/// which players never pick by hand.
pub(super) fn browsable(mut listed: RoomListing) -> RoomListing {
    listed.addons.retain(|a| !CareerKind::brought(&a.id));
    listed
}

/// How many pictures are downloaded at the same time, and how many before the ones that arrived are shown.
const PICTURE_JOBS: usize = 4;
const PICTURE_BATCH: usize = 12;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Picture {
    Icon(String),
    /// The icon of an addon only career rooms list, which the registry serves to the accounts that play them.
    RoomIcon(String),
    Avatar(String),
}

impl Picture {
    pub(super) fn url(&self) -> &str {
        match self {
            Self::Icon(url) | Self::RoomIcon(url) | Self::Avatar(url) => url,
        }
    }

    fn load(&self, cache: &Path, token: Option<&str>) -> Option<Arc<Image>> {
        match self {
            Self::Icon(url) => crate::features::news::image(&cache.join(ICONS_DIR), url),
            Self::RoomIcon(url) => crate::features::news::image_as(&cache.join(ICONS_DIR), url, token),
            Self::Avatar(url) => crate::features::news::image(&cache.join(AVATARS_DIR), url),
        }
    }
}

/// The next pictures of the catalog to load, the addons' icons first. `skip` holds what was already asked for.
pub(super) fn next_pictures(
    addons: &[Addon],
    creators: &[Creator],
    signed_in: bool,
    skip: &BTreeSet<String>,
) -> Vec<Picture> {
    let icons = addons.iter().filter_map(|a| {
        let url = a.icon.clone()?;
        if a.coop_only {
            signed_in.then_some(Picture::RoomIcon(url))
        } else {
            Some(Picture::Icon(url))
        }
    });
    let avatars = addons
        .iter()
        .flat_map(|a| a.owner().into_iter().chain(&a.publishers))
        .filter_map(|p| p.avatar.as_ref())
        .chain(creators.iter().filter_map(|c| c.avatar.as_ref()))
        .map(|url| Picture::Avatar(url.clone()));
    let mut taken = BTreeSet::new();
    icons
        .chain(avatars)
        .filter(|p| web_url(p.url()) && !skip.contains(p.url()) && taken.insert(p.url().to_owned()))
        .take(PICTURE_BATCH)
        .collect()
}

fn load_pictures(cache: &Path, wanted: &[Picture], token: Option<&str>) -> Vec<(Picture, Arc<Image>)> {
    std::thread::scope(|scope| {
        let jobs: Vec<_> = wanted
            .chunks(wanted.len().div_ceil(PICTURE_JOBS).max(1))
            .map(|part| {
                scope.spawn(move || {
                    part.iter()
                        .filter_map(|p| p.load(cache, token).map(|i| (p.clone(), i)))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        jobs.into_iter()
            .flat_map(|j| j.join().unwrap_or_default())
            .collect()
    })
}

pub(crate) fn avatar_dir(root: &Path) -> std::path::PathBuf {
    root.join(catalog::CACHE_DIR).join(AVATARS_DIR)
}

pub(super) fn fetch(root: &Path, source: &catalog::Feed, token: Option<String>) -> Fetched {
    let (addons, error) = match catalog::fetch_feed(root, source) {
        Ok(addons) => (Some(addons), None),
        Err(e) => (None, Some(e)),
    };
    let creators = publishers::fetch(root);
    let rooms = token.as_deref().map(|t| client::room_listing(t).map(browsable));
    Fetched {
        addons,
        error,
        creators,
        rooms,
    }
}

impl Browser {
    pub(crate) fn watch<H: Host<Self>>(cx: &mut Context<H>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let ticked = this.update(cx, |host, cx| {
                    let limit = if host.split().1.away {
                        ELSEWHERE_STALE
                    } else {
                        STALE
                    };
                    Self::refresh_if_stale(host, spread(limit), cx);
                });
                if ticked.is_err() {
                    break;
                }
            }
        })
    }

    /// Fetches the catalog, and syncs the stars after it, when the last fetch is older than `limit` and nothing
    /// holds the data folder.
    pub(super) fn refresh_if_stale<H: Host<Self>>(host: &mut H, limit: Duration, cx: &mut Context<H>) {
        let (b, needs) = host.split();
        if !needs.locked && b.stale_after(limit) {
            Self::fetch_catalog(host, cx);
            cx.notify();
        }
    }

    pub(super) fn record(
        &mut self,
        root: &Path,
        op: Op,
        ok: bool,
        title: String,
        detail: String,
        took: Duration,
    ) {
        let mut line = format!(
            "{} {title} ({})",
            if ok { "ok" } else { "failed" },
            took_text(took)
        );
        if !detail.is_empty() {
            line.push_str(&format!(": {detail}"));
        }
        catalog::log(root, &line);
        self.feed.note(Activity {
            at: SystemTime::now(),
            op,
            ok,
            title,
            detail,
            took,
        });
    }

    /// Fetches the catalog after something changed on the server, once any fetch under way is done.
    pub(crate) fn refetch_catalog<H: Host<Self>>(host: &mut H, cx: &mut Context<H>) {
        if host.split().0.feed.want_fetch() {
            Self::fetch_catalog(host, cx);
        }
    }

    pub(crate) fn fetch_catalog<H: Host<Self>>(host: &mut H, cx: &mut Context<H>) {
        let (b, needs) = host.split();
        if !b.feed.begin_fetch() {
            return;
        }
        let store = needs.store.clone();
        let root = store.root.clone();
        let source = b.source.clone();
        let token = b.rooms_token(needs.room_token);
        b.rooms.token = token.clone();
        let started = Instant::now();
        let visit = b.feed.visit();
        cx.spawn(async move |this, cx| {
            let fetched = cx
                .background_executor()
                .spawn(async move { fetch(&root, &source, token) })
                .await;
            let listed = this
                .update(cx, |host, cx| {
                    let (b, needs) = host.split();
                    if !b.feed.current(&visit) {
                        return None;
                    }
                    let read = fetched.addons.is_some();
                    b.take_fetched(&needs.store.root, fetched, started.elapsed());
                    let listed = read.then(|| b.addons.clone());
                    b.sync_updates(needs.library);
                    host.changed(state::BrowserChange::CatalogFetched, cx);
                    Self::load_catalog_pictures(host, cx);
                    Self::sync_stars(host, cx);
                    if host.split().0.feed.take_again() {
                        Self::fetch_catalog(host, cx);
                    }
                    cx.notify();
                    listed
                })
                .ok()
                .flatten();
            let Some(listed) = listed else {
                return;
            };
            let checks = cx
                .background_executor()
                .spawn(async move { withdrawn::refresh(&store, &listed) })
                .await;
            this.update(cx, |host, cx| {
                if !host.split().0.feed.current(&visit) {
                    return;
                }
                host.split().0.withdrawn = checks;
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Loads the pictures the catalog names after it is on screen, a few at a time, and shows each batch as it comes.
    fn load_catalog_pictures<H: Host<Self>>(host: &mut H, cx: &mut Context<H>) {
        let (b, needs) = host.split();
        if !b.feed.begin_pictures() {
            return;
        }
        let cache = needs.store.root.join(catalog::CACHE_DIR);
        let visit = b.feed.visit();
        cx.spawn(async move |this, cx| {
            let mut asked = BTreeSet::new();
            loop {
                let next = this.update(cx, |host, _| {
                    let (b, needs) = host.split();
                    if !b.feed.current(&visit) {
                        return None;
                    }
                    let skip = b
                        .icons
                        .keys()
                        .chain(b.avatars.keys())
                        .chain(&asked)
                        .cloned()
                        .collect();
                    let token = b.rooms.token.clone();
                    let wanted = if needs.locked {
                        Vec::new()
                    } else {
                        next_pictures(&b.addons, &b.creators, token.is_some(), &skip)
                    };
                    if wanted.is_empty() {
                        b.feed.pictures = false;
                        return None;
                    }
                    Some((wanted, token))
                });
                let Ok(Some((wanted, token))) = next else {
                    return;
                };
                asked.extend(wanted.iter().map(|p| p.url().to_owned()));
                let dir = cache.clone();
                let loaded = cx
                    .background_executor()
                    .spawn(async move { load_pictures(&dir, &wanted, token.as_deref()) })
                    .await;
                let shown = this.update(cx, |host, cx| {
                    let (b, _) = host.split();
                    if !b.feed.current(&visit) {
                        return;
                    }
                    for (picture, image) in loaded {
                        match picture {
                            Picture::Icon(url) | Picture::RoomIcon(url) => b.icons.insert(url, image),
                            Picture::Avatar(url) => b.avatars.insert(url, image),
                        };
                    }
                    cx.notify();
                });
                if shown.is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    fn take_fetched(&mut self, root: &Path, fetched: Fetched, took: Duration) {
        let from = host(&catalog::base_url()).to_owned();
        match (&fetched.error, &fetched.addons) {
            (Some(e), _) => self.record(
                root,
                Op::Catalog,
                false,
                trf!("Couldn't fetch the catalog from {host}", host = from),
                e.to_string(),
                took,
            ),
            (None, Some(addons)) => self.record(
                root,
                Op::Catalog,
                true,
                tr("Fetched the catalog").to_owned(),
                trf!(
                    "{addons} from {host}",
                    addons = trn(addons.len(), "{count} addon", "{count} addons"),
                    host = from
                ),
                took,
            ),
            (None, None) => {}
        }
        match &fetched.creators {
            Ok(creators) => catalog::log(
                root,
                &format!("ok fetched {} publishers from {from}", creators.len()),
            ),
            Err(e) => catalog::log(root, &format!("failed to fetch the publishers: {e}")),
        }
        if let Ok(creators) = fetched.creators {
            self.creators = creators;
        }
        self.feed.fetched(fetched.error, fetched.addons.is_some());
        let held: Vec<Addon> = self.addons.iter().filter(|a| a.coop_only).cloned().collect();
        if let Some(addons) = fetched.addons {
            self.addons = addons;
        }
        self.take_rooms(root, held, fetched.rooms);
    }

    pub(crate) fn sync_stars<H: Host<Self>>(host: &mut H, cx: &mut Context<H>) {
        let (b, _) = host.split();
        if !b.feed.begin_sync() {
            return;
        }
        let sent = b.stars.outgoing();
        let client = b.stars.client.clone();
        let started = Instant::now();
        let visit = b.feed.visit();
        cx.spawn(async move |this, cx| {
            let job = sent.clone();
            let result = cx
                .background_executor()
                .spawn(async move { stars::sync(&client, &job) })
                .await;
            this.update(cx, |host, cx| {
                let (b, needs) = host.split();
                if !b.feed.current(&visit) {
                    return;
                }
                if b.take_synced(&needs.store.root, &sent, result, started.elapsed()) {
                    Self::sync_stars(host, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn take_synced(
        &mut self,
        root: &Path,
        sent: &[stars::Change],
        result: std::result::Result<stars::Reply, Trouble>,
        took: Duration,
    ) -> bool {
        match result {
            Ok(reply) => {
                let applied = reply.applied;
                self.stars.synced(sent, reply, catalog::iso_now());
                self.catalog_revision = self.catalog_revision.wrapping_add(1);
                let detail = trf!(
                    "{sent}, {applied} applied · {starred} starred · {user}",
                    sent = trn(sent.len(), "{count} change sent", "{count} changes sent"),
                    applied = applied,
                    starred = self.stars.starred.len(),
                    user = self.stars.user.as_deref().unwrap_or(tr("no user yet"))
                );
                self.record(root, Op::Stars, true, tr("Synced stars").to_owned(), detail, took);
            }
            Err(e) => {
                self.stars.failed(e.to_string());
                let waiting = trn(
                    self.stars.pending.len(),
                    "{count} change waiting",
                    "{count} changes waiting",
                );
                self.record(
                    root,
                    Op::Stars,
                    false,
                    tr("Couldn't sync stars").to_owned(),
                    trf!("{error} · {waiting}", error = e, waiting = waiting),
                    took,
                );
            }
        }
        if let Err(e) = self.stars.save(root) {
            eprintln!("swofty-launcher: could not save the stars: {e}");
        }
        self.feed.synced()
    }

    pub(super) fn toggle_star<H: Host<Self>>(host: &mut H, id: &str, cx: &mut Context<H>) {
        let (b, needs) = host.split();
        let ticket = b.star(&needs.store.root, id);
        let visit = b.feed.visit();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(STAR_DELAY).await;
            this.update(cx, |host, cx| {
                if !host.split().0.feed.current(&visit) {
                    return;
                }
                let settled = host.split().0.feed.settled(ticket);
                if settled {
                    Self::sync_stars(host, cx);
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn star(&mut self, root: &Path, id: &str) -> u64 {
        let listed = self.find(id).map_or(0, |a| a.stars);
        let on = self.stars.toggle(id, listed, catalog::iso_now());
        if let Err(e) = self.stars.save(root) {
            eprintln!("swofty-launcher: could not save the stars: {e}");
        }
        catalog::log(
            root,
            &format!(
                "{} {id}, {} waiting",
                if on { "starred" } else { "unstarred" },
                self.stars.pending.len()
            ),
        );
        self.catalog_revision = self.catalog_revision.wrapping_add(1);
        self.feed.next_star()
    }

    pub(crate) fn sync_updates(&mut self, library: &Library) {
        // Catalog refreshes and library reloads both change cached filters and dependency previews.
        self.catalog_revision = self.catalog_revision.wrapping_add(1);
        self.needs_cache.borrow_mut().clear();
        let installed = library
            .addons
            .iter()
            .filter(|a| !matches!(a.source, Source::Builtin | Source::Importer))
            .map(|a| &a.manifest);
        self.updates = catalog::updates(installed, &self.addons, &current_version());
    }

    pub(super) fn tick<H: Host<Self>>(host: &mut H, cx: &mut Context<H>) {
        let (b, _) = host.split();
        if b.ticking {
            return;
        }
        b.ticking = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(150)).await;
                let done = this
                    .update(cx, |host, cx| {
                        let b = host.split().0;
                        let done = b.working.is_empty();
                        if done {
                            b.ticking = false;
                        }
                        cx.notify();
                        done
                    })
                    .unwrap_or(true);
                if done {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn fetch_details<H: Host<Self>>(host: &mut H, id: &str, cx: &mut Context<H>) {
        let (b, needs) = host.split();
        if !b.loading.insert(id.to_owned()) {
            return;
        }
        let root = needs.store.root.clone();
        let token = b
            .find(id)
            .filter(|a| a.coop_only)
            .and_then(|_| b.rooms_token(needs.room_token));
        let id = id.to_owned();
        let started = Instant::now();
        let visit = b.feed.visit();
        cx.spawn(async move |this, cx| {
            let job = id.clone();
            let result = cx
                .background_executor()
                .spawn(async move { catalog::fetch_one_as(&root, &job, token.as_deref()) })
                .await;
            this.update(cx, |host, cx| {
                let (b, needs) = host.split();
                if !b.feed.current(&visit) {
                    return;
                }
                b.take_details(&needs.store.root, id.clone(), result, started.elapsed());
                if let Some(a) = host.split().0.details.get(&id).cloned() {
                    Browser::load_media(host, &a, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn take_details(
        &mut self,
        root: &Path,
        id: String,
        result: std::result::Result<Addon, Trouble>,
        took: Duration,
    ) {
        self.loading.remove(&id);
        match result {
            Ok(a) => {
                let detail = trf!(
                    "{versions} · {trend}",
                    versions = trn(a.versions.len(), "{count} version", "{count} versions"),
                    trend = if a.trend.is_some() {
                        tr("30-day trend")
                    } else {
                        tr("no trend")
                    }
                );
                self.record(
                    root,
                    Op::Details,
                    true,
                    trf!("Fetched {name}", name = a.name),
                    detail,
                    took,
                );
                self.details.insert(id, a);
            }
            Err(e) => self.record(
                root,
                Op::Details,
                false,
                trf!("Couldn't fetch {id}", id = id),
                e.to_string(),
                took,
            ),
        }
    }
}

impl Shell {
    /// The update the addon's own row and page offer. None for one an F1 Manager 2024 room keeps at its own version.
    pub(crate) fn catalog_update(&self, id: &str) -> Option<&Update> {
        if self.browser.game == swofty_core::game::GameId::F1Manager24 && self.manager_room_holds(id) {
            return None;
        }
        self.browser.updates.iter().find(|u| u.id == id)
    }

    /// Whether the registry withdrew the version of `m` that is installed ([`withdrawn`]).
    pub(crate) fn withdrawn(&self, m: &swofty_core::manifest::AddonManifest) -> bool {
        !self.store.is_builtin(&m.id) && self.browser.withdrawn.is_withdrawn(&m.id, &m.version)
    }

    pub(super) fn installed_version(&self, id: &str) -> Option<semver::Version> {
        installed_version(self.browser_library(), id)
    }

    pub(super) fn open_details(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.root_focus, cx);
        self.browser.detail_tab = DetailTab::Overview;
        self.browser.comments.leave();
        self.browser.about_open = false;
        self.browse(View::Addon(id.to_owned()), cx);
    }

    /// Opens Discover on an addon's page from a link: `<addon id>`, then optionally `:versions`, or `:comments`
    /// and a comment id to scroll to.
    pub(crate) fn open_addon_link(&mut self, link: &str, cx: &mut Context<Self>) {
        let mut parts = link.splitn(3, ':');
        let Some(id) = parts.next().filter(|id| !id.is_empty()) else {
            return;
        };
        match (parts.next().unwrap_or_default(), parts.next()) {
            ("comments", Some(comment)) => crate::features::comments::open_comment(self, id, comment, cx),
            ("comments", None) => {
                self.discover_addon(id, cx);
                self.browser.comments.jump = true;
            }
            (tab, _) => {
                self.discover_addon(id, cx);
                if tab == "versions" {
                    self.browser.detail_tab = DetailTab::Versions;
                }
            }
        }
    }
}
