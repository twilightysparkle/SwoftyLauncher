//! Addon comments: the Comments tab of an addon's page in Discover. It loads the thread when the tab opens,
//! sorts it Top or Newest with the pinned comment first, and lets a signed-in player post, reply, like, edit and
//! delete their own comments, and report other people's; an addon's publishers and staff also pin and delete.
//! `SWOFTY_SOCIAL_MOCK=1` (debug builds) serves a made-up thread without the network.

mod actions;
mod mock;
#[cfg(test)]
mod tests;
mod thread;
mod view;

use std::collections::{BTreeSet, HashSet};
use std::time::{Duration, Instant};

use gpui_kit::component::input::{InputEvent, TextareaState};
use gpui_kit::*;
use swofty_core::catalog::Addon;
use swofty_core::game::GameId;
use swofty_core::social::client::Muted;
use swofty_core::social::comments::Sort;
use swofty_core::social::{Notification, NotificationKind};
use swofty_i18n::tr;

use crate::shell::Shell;
use thread::Thread;

/// How old the thread on show gets before opening its page again loads it afresh.
const STALE: Duration = Duration::from_secs(30);

/// Where the thread of the addon on show is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Load {
    Idle,
    Loading,
    Ready,
    /// The server has no comments to give: offline, or too old to have them.
    Unavailable,
}

/// The Comments tab's state: the thread of one addon and what the player is doing to it.
pub(crate) struct Comments {
    addon: Option<String>,
    sort: Sort,
    load: Load,
    thread: Thread,
    /// Counts the loads, so an answer to an older one is dropped.
    generation: u64,
    /// Counts the refreshes of the thread on show, so an answer to an older one is dropped.
    refreshes: u64,
    /// When the server last gave the thread on show.
    loaded_at: Option<Instant>,
    /// The page visit the thread was last drawn in, cleared when an addon's page opens.
    visit: Option<usize>,
    more_loading: bool,
    replies_loading: BTreeSet<String>,
    composer: Entity<TextareaState>,
    reply: Entity<TextareaState>,
    edit: Entity<TextareaState>,
    /// The comment whose reply box is open.
    replying: Option<String>,
    /// The comment being edited in place.
    editing: Option<String>,
    /// A post, reply or edit is on its way.
    sending: bool,
    /// What went wrong with the player's last action, shown over the thread.
    error: Option<String>,
    /// The comment a notification opened the tab on, marked until another addon opens.
    highlight: Option<String>,
    /// Whether the page still has to scroll to [`Comments::highlight`].
    scroll_to: bool,
    /// Whether the page still has to scroll to the comments.
    pub(crate) jump: bool,
    /// The box whose text the content screening refused, and what the server said, until that text changes.
    refused: Option<(EntityId, String)>,
    /// The speaking ban the last post, reply or edit met, which keeps the boxes shut until it ends.
    muted: Option<Muted>,
    avatars_asked: HashSet<String>,
    _inputs: Vec<Subscription>,
}

impl Comments {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Shell>) -> Self {
        let composer = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(tr("Leave a comment…"))
                .auto_grow(2, 10)
        });
        let reply = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(tr("Write a reply…"))
                .auto_grow(1, 8)
        });
        let edit = cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 10));
        let notify =
            |s: &mut Shell, input: Entity<TextareaState>, e: &InputEvent, cx: &mut Context<Shell>| {
                if matches!(e, InputEvent::Change) {
                    let c = &mut s.browser.comments;
                    if c.refused.as_ref().is_some_and(|(id, _)| *id == input.entity_id()) {
                        c.refused = None;
                    }
                    cx.notify();
                }
            };
        let inputs = vec![
            cx.subscribe(&composer, notify),
            cx.subscribe(&reply, notify),
            cx.subscribe(&edit, notify),
        ];
        Self {
            addon: None,
            sort: Sort::Top,
            load: Load::Idle,
            thread: Thread::default(),
            generation: 0,
            refreshes: 0,
            loaded_at: None,
            visit: None,
            more_loading: false,
            replies_loading: BTreeSet::new(),
            composer,
            reply,
            edit,
            replying: None,
            editing: None,
            sending: false,
            error: None,
            highlight: None,
            scroll_to: false,
            jump: false,
            refused: None,
            muted: None,
            avatars_asked: HashSet::new(),
            _inputs: inputs,
        }
    }

    /// How many comments `a` has: the loaded thread's count once it is in, else the catalog's.
    pub(crate) fn count_for(&self, a: &Addon) -> u32 {
        if self.addon.as_deref() == Some(a.id.as_str()) && self.load == Load::Ready {
            self.thread.count
        } else if a.comments == 0 && mocked() {
            mock::count(&a.id)
        } else {
            a.comments
        }
    }
}

/// Whether the comments are made up, for screenshots and tests: `SWOFTY_SOCIAL_MOCK` in a debug build.
fn mocked() -> bool {
    cfg!(debug_assertions) && std::env::var_os("SWOFTY_SOCIAL_MOCK").is_some_and(|v| !v.is_empty())
}

/// Whether a thread the server gave at `at` wants loading again at `now`: never given, or older than [`STALE`].
fn stale(at: Option<Instant>, now: Instant) -> bool {
    at.is_none_or(|at| now.saturating_duration_since(at) >= STALE)
}

/// Opens Discover on the addon `addon`'s page, scrolled to the comment `comment` and marking it, as a
/// notification about it asks.
pub(crate) fn open_comment(shell: &mut Shell, addon: &str, comment: &str, cx: &mut Context<Shell>) {
    shell.discover_addon(addon, cx);
    let c = &mut shell.browser.comments;
    if c.addon.as_deref() == Some(addon) {
        c.addon = None;
    }
    c.highlight = Some(comment.to_owned());
    c.scroll_to = true;
    cx.notify();
}

/// The game an addon is for, as its newest version the registry lists says, when that is a game this launcher knows.
pub(crate) fn addon_game(a: &Addon) -> Option<GameId> {
    a.latest
        .iter()
        .chain(&a.versions)
        .find_map(|v| GameId::parse(&v.game))
}

/// The game of the addon a comment or publishing notification is about, as far as the launcher knows without asking the
/// registry: the game the notification names, else the game whose catalog in `catalogs` lists the addon. None for
/// any other notification.
pub(crate) fn known_game<'a>(
    n: &Notification,
    catalogs: impl IntoIterator<Item = (GameId, &'a [Addon])>,
) -> Option<GameId> {
    let comment = matches!(
        n.kind,
        NotificationKind::CommentOnAddon | NotificationKind::CommentReply | NotificationKind::CommentPinned
    );
    if !comment && !n.kind.copublish() {
        return None;
    }
    let field = |key: &str| n.data.get(key).and_then(serde_json::Value::as_str);
    if let Some(game) = field("game").and_then(GameId::parse) {
        return Some(game);
    }
    let addon = field("addon")?;
    catalogs
        .into_iter()
        .find(|(_, listed)| listed.iter().any(|a| a.id == addon))
        .map(|(game, _)| game)
}
