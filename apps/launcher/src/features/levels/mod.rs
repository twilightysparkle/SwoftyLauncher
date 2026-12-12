//! The Levels tab of a game with custom levels: the levels players uploaded, the ones made in the editor here and
//! the downloaded ones, to search, sort and read about, play in the game, open in the editor, upload and delete.

mod addons;
mod detail;
mod jobs;
mod mock;
mod page;

pub(crate) use addons::{level_content_tag, used_text};

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use swofty_core::games::Unreadable;
use swofty_core::games::overcooked_2::levels::api::Level;
use swofty_core::games::overcooked_2::levels::{Envelope, Local, Origin};
use swofty_i18n::tr;

use crate::shell::Shell;

const STALE: Duration = Duration::from_secs(5 * 60);
const THUMBS_DIR: &str = "level-thumbnails";
const CARD_W: f32 = 300.;
const GAP: f32 = 14.;

/// Which levels the page shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Show {
    All,
    Mine,
    Downloaded,
}

impl Show {
    pub(crate) const ALL: [Show; 3] = [Self::All, Self::Mine, Self::Downloaded];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::All => tr("All levels"),
            Self::Mine => tr("My levels"),
            Self::Downloaded => tr("Downloaded"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sort {
    Newest,
    Plays,
    Stars,
    Downloads,
    Name,
}

impl Sort {
    pub(crate) const ALL: [Sort; 5] = [
        Self::Newest,
        Self::Plays,
        Self::Stars,
        Self::Downloads,
        Self::Name,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Newest => tr("Newest"),
            Self::Plays => tr("Most played"),
            Self::Stars => tr("Most stars"),
            Self::Downloads => tr("Most downloads"),
            Self::Name => tr("Name A–Z"),
        }
    }
}

/// What a level being worked on is waiting for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Work {
    Downloading,
    Uploading,
    Deleting,
}

/// Where a level made here stands on the server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shared {
    /// Not uploaded yet.
    No,
    /// Uploaded, and saved again since.
    Behind {
        here: u32,
        there: u32,
    },
    Yes,
}

/// One level as the page shows it: what the server lists and the copies on this computer.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Entry<'a> {
    pub(crate) online: Option<&'a Level>,
    pub(crate) mine: Option<&'a Local>,
    pub(crate) downloaded: Option<&'a Local>,
}

impl<'a> Entry<'a> {
    /// The envelope shown: the one made here, else the server's, else the downloaded copy's.
    pub(crate) fn envelope(&self) -> &'a Envelope {
        self.mine
            .map(|l| &l.envelope)
            .or(self.online.map(|l| &l.envelope))
            .or(self.downloaded.map(|l| &l.envelope))
            .expect("an entry has a level")
    }

    pub(crate) fn id(&self) -> &'a str {
        &self.envelope().id
    }

    pub(crate) fn author(&self) -> &'a str {
        match self.online {
            Some(l) => l.author(),
            None => &self.envelope().author,
        }
    }

    pub(crate) fn shared(&self) -> Option<Shared> {
        let mine = self.mine?;
        Some(match self.online {
            None => Shared::No,
            Some(l) if l.envelope.version < mine.envelope.version => Shared::Behind {
                here: mine.envelope.version,
                there: l.envelope.version,
            },
            Some(_) => Shared::Yes,
        })
    }

    /// The folder Play in game plays without a download: the one made here, else a downloaded copy as new as
    /// the server's.
    pub(crate) fn playable(&self) -> Option<&'a PathBuf> {
        if let Some(mine) = self.mine {
            return Some(&mine.dir);
        }
        let copy = self.downloaded?;
        match self.online {
            Some(l) if l.envelope.version > copy.envelope.version => None,
            _ => Some(&copy.dir),
        }
    }

    /// The thumbnail shown: a copy's file on this computer, else the server's.
    pub(crate) fn thumbnail_file(&self) -> Option<&'a PathBuf> {
        self.mine.or(self.downloaded).and_then(|l| l.thumbnail.as_ref())
    }

    fn matches(&self, terms: &[String]) -> bool {
        let e = self.envelope();
        let hay = [
            e.name.as_str(),
            e.description.as_str(),
            self.author(),
            e.kitchen(),
            e.id.as_str(),
        ]
        .join("\n")
        .to_lowercase();
        terms.iter().all(|t| hay.contains(t.as_str()))
    }

    fn shown_in(&self, show: Show) -> bool {
        match show {
            Show::All => true,
            Show::Mine => self.mine.is_some(),
            Show::Downloaded => self.downloaded.is_some(),
        }
    }
}

/// Every level: the server's in its order, then the ones only on this computer.
pub(crate) fn entries<'a>(online: &'a [Level], local: &'a [Local]) -> Vec<Entry<'a>> {
    let here = |id: &str, origin: Origin| local.iter().find(|l| l.origin == origin && l.id() == id);
    let mut all: Vec<Entry<'a>> = online
        .iter()
        .map(|l| Entry {
            online: Some(l),
            mine: here(l.id(), Origin::Mine),
            downloaded: here(l.id(), Origin::Downloaded),
        })
        .collect();
    for l in local {
        if all.iter().any(|e| e.id() == l.id()) {
            continue;
        }
        all.push(Entry {
            online: None,
            mine: here(l.id(), Origin::Mine),
            downloaded: here(l.id(), Origin::Downloaded),
        });
    }
    all
}

/// The words of a search, lowercase.
pub(crate) fn terms(search: &str) -> Vec<String> {
    search.split_whitespace().map(str::to_lowercase).collect()
}

/// The entries `show` and the search `terms` keep, in `sort` order.
pub(crate) fn shown<'a>(entries: &[Entry<'a>], show: Show, terms: &[String], sort: Sort) -> Vec<Entry<'a>> {
    let mut kept: Vec<Entry<'a>> = entries
        .iter()
        .filter(|e| e.shown_in(show) && e.matches(terms))
        .copied()
        .collect();
    let name = |e: &Entry| e.envelope().name.to_lowercase();
    let count = |e: &Entry, f: fn(&Level) -> u64| e.online.map_or(0, f);
    kept.sort_by(|a, b| {
        let first = match sort {
            Sort::Newest => match (a.online, b.online) {
                (Some(x), Some(y)) => y.updated.cmp(&x.updated),
                (None, Some(_)) => std::cmp::Ordering::Less,
                (Some(_), None) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            },
            Sort::Plays => count(b, |l| l.plays).cmp(&count(a, |l| l.plays)),
            Sort::Stars => count(b, |l| l.stars).cmp(&count(a, |l| l.stars)),
            Sort::Downloads => count(b, |l| l.downloads).cmp(&count(a, |l| l.downloads)),
            Sort::Name => std::cmp::Ordering::Equal,
        };
        first.then_with(|| name(a).cmp(&name(b)))
    });
    kept
}

pub(crate) struct Levels {
    pub(crate) online: Vec<Level>,
    pub(crate) local: Vec<Local>,
    pub(crate) unreadable: Vec<Unreadable>,
    pub(crate) images: HashMap<String, Arc<Image>>,
    asked: HashSet<String>,
    pub(crate) search: Entity<InputState>,
    pub(crate) show: Show,
    pub(crate) sort: Sort,
    /// The level whose page is open.
    pub(crate) open: Option<String>,
    pub(crate) fetching: bool,
    pub(crate) checked: Option<Instant>,
    /// The last fetch reached the server.
    pub(crate) reached: bool,
    pub(crate) trouble: Option<String>,
    pub(crate) working: HashMap<String, Work>,
    /// A session the launcher sent commands to that it did not start, whose answers it reads.
    pub(crate) elsewhere: Option<PathBuf>,
    pub(crate) scroll: ScrollHandle,
    pub(crate) smooth: crate::ui::scroll::SmoothScroll,
    _search: Subscription,
}

impl Levels {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Shell>) -> Self {
        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr("Search levels, chefs, kitchens")));
        let changed = cx.subscribe(&search, |_, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change) {
                cx.notify();
            }
        });
        Self {
            online: Vec::new(),
            local: Vec::new(),
            unreadable: Vec::new(),
            images: HashMap::new(),
            asked: HashSet::new(),
            search,
            show: Show::All,
            sort: Sort::Newest,
            open: None,
            fetching: false,
            checked: None,
            reached: false,
            trouble: None,
            working: HashMap::new(),
            elsewhere: None,
            scroll: ScrollHandle::new(),
            smooth: Default::default(),
            _search: changed,
        }
    }

    pub(crate) fn entries(&self) -> Vec<Entry<'_>> {
        entries(&self.online, &self.local)
    }

    pub(crate) fn entry(&self, id: &str) -> Option<Entry<'_>> {
        self.entries().into_iter().find(|e| e.id() == id)
    }

    pub(crate) fn name_of(&self, id: &str) -> String {
        self.entry(id)
            .map_or_else(|| id.to_owned(), |e| e.envelope().name.clone())
    }

    fn stale(&self) -> bool {
        !self.fetching && self.checked.is_none_or(|t| t.elapsed() >= STALE)
    }
}

#[cfg(test)]
mod tests {
    use super::page::card_fit;
    use super::{Entry, Shared, Show, Sort, entries, shown, terms};
    use std::path::PathBuf;
    use swofty_core::games::overcooked_2::levels::api::Level;
    use swofty_core::games::overcooked_2::levels::{Base, Envelope, Local, Origin, Players};

    fn envelope(id: &str, name: &str, version: u32) -> Envelope {
        Envelope {
            schema: 1,
            game: "overcooked_2".into(),
            id: id.into(),
            name: name.into(),
            description: "Two kitchens, one hatch.".into(),
            author: "maker".into(),
            version,
            base: Base {
                scene: "Scene_World1_Level1".into(),
                title: "1-1".into(),
            },
            players: Players { min: 1, max: 4 },
            time_limit: Some(180),
            core: None,
            addons: Vec::new(),
        }
    }

    fn online(id: &str, name: &str, version: u32, plays: u64, updated: &str) -> Level {
        let mut envelope = envelope(id, name, version);
        envelope.description = String::new();
        envelope.base = Base {
            scene: "Scene_World2_Level3".into(),
            title: "2-3".into(),
        };
        let mut level: Level = serde_json::from_value(serde_json::to_value(envelope).unwrap()).unwrap();
        level.uploader.id = "1".into();
        level.uploader.name = "chef".into();
        level.plays = plays;
        level.stars = 100 - plays;
        level.downloads = plays / 2;
        level.updated = updated.into();
        level
    }

    fn local(id: &str, name: &str, version: u32, origin: Origin) -> Local {
        Local {
            envelope: envelope(id, name, version),
            dir: PathBuf::from(format!("/data/levels/{}/{id}", origin.dir_name())),
            origin,
            thumbnail: Some(PathBuf::from(format!("/data/levels/{id}.png"))),
        }
    }

    fn ids(list: &[Entry]) -> Vec<String> {
        list.iter().map(|e| e.id().to_owned()).collect()
    }

    #[test]
    fn the_server_and_this_computer_merge_into_one_entry_per_level() {
        let online = vec![
            online("aaaaaaaaaaaa", "Rush Hour", 2, 40, "2026-11-29T01:00:00Z"),
            online("bbbbbbbbbbbb", "Hatch", 5, 9, "2026-11-29T03:00:00Z"),
        ];
        let local = vec![
            local("aaaaaaaaaaaa", "Rush Hour", 3, Origin::Mine),
            local("bbbbbbbbbbbb", "Hatch", 4, Origin::Downloaded),
            local("cccccccccccc", "Draft", 1, Origin::Mine),
        ];
        let all = entries(&online, &local);
        assert_eq!(ids(&all), ["aaaaaaaaaaaa", "bbbbbbbbbbbb", "cccccccccccc"]);
        let rush = all[0];
        assert_eq!(rush.envelope().version, 3);
        assert_eq!(rush.author(), "chef");
        assert_eq!(rush.shared(), Some(Shared::Behind { here: 3, there: 2 }));
        assert_eq!(rush.playable(), Some(&local[0].dir));
        let hatch = all[1];
        assert_eq!(hatch.shared(), None);
        assert_eq!(
            hatch.playable(),
            None,
            "the server has a newer version than the copy"
        );
        assert_eq!(hatch.thumbnail_file(), local[1].thumbnail.as_ref());
        let draft = all[2];
        assert_eq!(draft.shared(), Some(Shared::No));
        assert_eq!(draft.author(), "maker");
        assert_eq!(draft.playable(), Some(&local[2].dir));
    }

    #[test]
    fn cards_fill_the_row_up_to_a_limit() {
        assert_eq!(card_fit(1200., usize::MAX), (3, 389.));
        assert_eq!(card_fit(1600., usize::MAX), (5, 307.));
        assert_eq!(card_fit(1600., 3), (3, 523.));
        assert_eq!(card_fit(200., 3), (1, 199.));
        assert_eq!(card_fit(1200., 0), (1, 1199.));
    }

    #[test]
    fn the_page_filters_by_section_and_search_and_sorts() {
        let online = vec![
            online("aaaaaaaaaaaa", "Rush Hour", 2, 40, "2026-11-29T01:00:00Z"),
            online("bbbbbbbbbbbb", "Hatch", 5, 9, "2026-11-29T03:00:00Z"),
        ];
        let local = vec![
            local("bbbbbbbbbbbb", "Hatch", 5, Origin::Downloaded),
            local("cccccccccccc", "Draft", 1, Origin::Mine),
        ];
        let all = entries(&online, &local);
        let none: &[String] = &[];
        assert_eq!(
            ids(&shown(&all, Show::All, none, Sort::Newest)),
            ["cccccccccccc", "bbbbbbbbbbbb", "aaaaaaaaaaaa"]
        );
        assert_eq!(
            ids(&shown(&all, Show::All, none, Sort::Plays)),
            ["aaaaaaaaaaaa", "bbbbbbbbbbbb", "cccccccccccc"]
        );
        assert_eq!(
            ids(&shown(&all, Show::All, none, Sort::Stars)),
            ["bbbbbbbbbbbb", "aaaaaaaaaaaa", "cccccccccccc"]
        );
        assert_eq!(
            ids(&shown(&all, Show::All, none, Sort::Name)),
            ["cccccccccccc", "bbbbbbbbbbbb", "aaaaaaaaaaaa"]
        );
        assert_eq!(
            ids(&shown(&all, Show::Mine, none, Sort::Newest)),
            ["cccccccccccc"]
        );
        assert_eq!(
            ids(&shown(&all, Show::Downloaded, none, Sort::Newest)),
            ["bbbbbbbbbbbb"]
        );
        assert_eq!(
            ids(&shown(&all, Show::All, &terms("CHEF 2-3 rush"), Sort::Name)),
            ["aaaaaaaaaaaa"]
        );
        assert_eq!(
            ids(&shown(&all, Show::All, &terms("one hatch"), Sort::Name)),
            ["cccccccccccc"]
        );
        assert!(shown(&all, Show::Mine, &terms("rush"), Sort::Name).is_empty());
        assert_eq!(all[1].playable(), Some(&local[0].dir));
    }
}
