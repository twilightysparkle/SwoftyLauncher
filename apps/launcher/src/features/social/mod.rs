//! Friends, direct messages, presence, social notifications, profiles, room invites, room chat and reports: the
//! launcher's state for the signed-in player, its pages, and the accessors the top bar and other pages read.

pub(crate) mod add_friend;
mod addon_api;
pub(crate) mod avatar;
mod chat;
pub(crate) mod dock;
pub(crate) mod format;
mod friends;
mod invitations;
pub(crate) mod invite;
pub(crate) mod people;
mod popups;
pub(crate) mod presence;
pub(crate) mod profile;
pub(crate) mod profile_edit;
pub(crate) mod recent;
pub(crate) mod report;
pub(crate) mod reports;
pub(crate) mod room_chat;
mod session;
pub(crate) mod state;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use gpui_kit::*;
use swofty_core::game::GameId;
use swofty_core::social::client::{Client, Muted};
use swofty_core::social::events::Poll;
use swofty_core::social::{ActivityKind, ActivityReport, Notification, RecentPlayer, Status, UserCard};
use swofty_i18n::tr;

use crate::shell::Shell;
use invite::InvitedRoom;
pub(crate) use state::{Data, Load};

/// A message the server's screening turned down: the conversation, the text put back, and the server's sentence.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Blocked {
    pub(crate) conversation: String,
    pub(crate) text: String,
    pub(crate) message: String,
}

/// The addon a notification points at, the comment there if it is about one, and the notification.
struct Pointed {
    notification: String,
    addon: String,
    comment: Option<String>,
}

/// The input boxes, scroll positions and open dialogs of the Friends page.
pub(crate) struct Ui {
    pub(crate) search: Entity<InputState>,
    pub(crate) composer: Entity<TextareaState>,
    pub(crate) add: Entity<InputState>,
    pub(crate) add_open: bool,
    pub(crate) add_results: Vec<UserCard>,
    /// The text the results are for.
    pub(crate) add_searched: String,
    pub(crate) add_busy: bool,
    pub(crate) add_error: Option<String>,
    /// People asked from the dialog this time, by id.
    pub(crate) add_requested: HashSet<String>,
    pub(crate) add_ticket: u64,
    /// Unsent text per conversation.
    pub(crate) drafts: HashMap<String, String>,
    pub(crate) messages: ScrollHandle,
    pub(crate) rail: ScrollHandle,
    pub(crate) menu: bool,
    /// A link waiting for "Leave the launcher?".
    pub(crate) link: Option<String>,
    /// The message screening blocked, shown under the composer until its text changes.
    pub(crate) blocked: Option<Blocked>,
    /// The speaking ban the last send met, which keeps the composer shut until it ends.
    pub(crate) muted: Option<Muted>,
    pub(crate) copied: Option<Instant>,
}

/// The social side of the launcher for whoever is signed in.
pub(crate) struct Social {
    pub(crate) data: Data,
    /// The newest notification this account cleared; the server's ids sort by age.
    cleared_up_to: Option<String>,
    pub(crate) load: Load,
    /// Debug builds with `SWOFTY_SOCIAL_MOCK=1`: made-up data and actions that only change it locally;
    /// `SWOFTY_SOCIAL_MOCK=offline` acts as if the server had no social API.
    pub(crate) mock: bool,
    /// The session token the data belongs to.
    pub(crate) token: Option<String>,
    /// The friend whose conversation is open.
    pub(crate) selected: Option<String>,
    /// Whose profile the Profile page shows, by handle or id; `None` is the player's own.
    pub(crate) profile_target: Option<String>,
    pub(crate) profile: profile::ProfileView,
    pub(crate) editor: Option<profile_edit::Editor>,
    pub(crate) invites: invite::Invites,
    pub(crate) room_chat: room_chat::RoomChatView,
    pub(crate) report: Option<report::ReportDialog>,
    pub(crate) reports: reports::ReportsView,
    /// The launcher marked the player away on its own.
    pub(crate) set_away: bool,
    pub(crate) last_input: Instant,
    pub(crate) focused: bool,
    /// What the server was last told the launcher is doing, and what it is doing now and since when.
    pub(crate) sent_activity: Option<ActivityReport>,
    pub(crate) activity: Option<(ActivityReport, Instant)>,
    /// The events poll can't reach the server right now.
    pub(crate) offline: bool,
    /// Members of the rooms this launcher was in this session, with when it last saw them.
    pub(crate) raced_with: Vec<RecentPlayer>,
    /// The server's list of people the player was in rooms with, once it answered.
    pub(crate) recent: Option<Vec<RecentPlayer>>,
    pub(crate) dock: dock::Dock,
    pub(crate) ui: Ui,
    pub(crate) window: AnyWindowHandle,
    poll: Option<Poll>,
    pump: Option<Task<()>>,
    _tick: Task<()>,
    addon_bridge: std::sync::Arc<addon_api::Bridge>,
    _addon_api: Task<()>,
    _subs: Vec<Subscription>,
}

impl Social {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Shell>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Search friends")));
        let composer = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 6)
                .submit_on_enter(true)
        });
        let add = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Username")));
        let subs = vec![
            cx.subscribe(&search, |_, _, e: &InputEvent, cx| {
                if matches!(e, InputEvent::Change) {
                    cx.notify();
                }
            }),
            cx.subscribe_in(
                &composer,
                window,
                |this: &mut Shell, _, e: &InputEvent, window, cx| match e {
                    InputEvent::PressEnter { shift: false, .. } => this.social_send(window, cx),
                    InputEvent::Change => {
                        let text = this.social.ui.composer.read(cx).value();
                        if this
                            .social
                            .ui
                            .blocked
                            .as_ref()
                            .is_some_and(|b| b.text != text.as_ref())
                        {
                            this.social.ui.blocked = None;
                        }
                        cx.notify();
                    }
                    _ => {}
                },
            ),
            cx.subscribe_in(
                &add,
                window,
                |this: &mut Shell, _, e: &InputEvent, _, cx| match e {
                    InputEvent::Change => this.social_add_typed(cx),
                    InputEvent::PressEnter { .. } => this.social_add_enter(cx),
                    _ => {}
                },
            ),
            cx.observe_keystrokes(|this: &mut Shell, _, _, cx| this.social_input(cx)),
            cx.observe_window_activation(window, |this: &mut Shell, window, cx| {
                this.social.focused = window.is_window_active();
                if this.social.focused {
                    this.social_read_open(cx);
                    this.social_input(cx);
                }
            }),
        ];
        Self {
            data: Data::default(),
            cleared_up_to: None,
            load: Load::Off,
            mock: cfg!(debug_assertions) && std::env::var_os("SWOFTY_SOCIAL_MOCK").is_some_and(|v| v != "0"),
            token: None,
            selected: None,
            profile_target: None,
            profile: Default::default(),
            editor: None,
            invites: Default::default(),
            room_chat: Default::default(),
            report: None,
            reports: Default::default(),
            set_away: false,
            last_input: Instant::now(),
            focused: true,
            sent_activity: None,
            activity: None,
            offline: false,
            raced_with: Vec::new(),
            recent: None,
            dock: Default::default(),
            ui: Ui {
                search,
                composer,
                add,
                add_open: false,
                add_results: Vec::new(),
                add_searched: String::new(),
                add_busy: false,
                add_error: None,
                add_requested: HashSet::new(),
                add_ticket: 0,
                drafts: HashMap::new(),
                messages: ScrollHandle::new(),
                rail: ScrollHandle::new(),
                menu: false,
                link: None,
                blocked: None,
                muted: None,
                copied: None,
            },
            window: window.window_handle(),
            poll: None,
            pump: None,
            _tick: Shell::social_ticker(cx),
            addon_bridge: Default::default(),
            _addon_api: Shell::addon_api_ticker(cx),
            _subs: subs,
        }
    }

    /// The status the player shows with: what they chose, away when the launcher set it, offline when signed out
    /// or when the server has no friends to offer.
    pub(crate) fn my_status(&self) -> Status {
        if matches!(self.load, Load::Off | Load::Unavailable | Load::Banned(_)) {
            return Status::Offline;
        }
        self.data
            .me
            .as_ref()
            .and_then(|p| p.status)
            .unwrap_or(Status::Online)
    }

    /// What the player is doing, when they are online and in the game or a room: "In F1 25 · Time Trial".
    pub(crate) fn my_activity_text(&self) -> Option<String> {
        if self.my_status() != Status::Online {
            return None;
        }
        let (now, _) = self.activity.as_ref()?;
        (now.kind != ActivityKind::Launcher).then(|| now.text.clone())
    }

    /// Picks a status by hand. It sticks: the launcher never changes a status the player chose.
    pub(crate) fn set_status(&mut self, status: Status, cx: &mut Context<Shell>) {
        self.set_away = false;
        if let Some(me) = self.data.me.as_mut() {
            me.status = Some(status);
        }
        self.patch_status(status, cx);
        cx.notify();
    }

    /// Unread messages plus incoming friend requests, for the Friends tab's badge.
    pub(crate) fn unread_total(&self) -> usize {
        (self.data.unread_messages() as usize) + self.data.incoming.len()
    }

    pub(crate) fn profile_name(&self, token: &str) -> Option<&str> {
        let name = self.data.me.as_ref()?.user.name.trim();
        (self.token.as_deref() == Some(token) && !name.is_empty()).then_some(name)
    }

    /// The player's handle, once the server said it.
    pub(crate) fn my_handle(&self) -> Option<String> {
        self.data.me.as_ref().map(|p| p.user.handle.clone())
    }

    /// The social notifications, newest first.
    pub(crate) fn notifications(&self) -> Vec<Notification> {
        self.data
            .notifications
            .iter()
            .filter(|notice| state::listed(notice, self.cleared_up_to.as_deref()))
            .cloned()
            .collect()
    }

    /// Hides the current list for good and marks it read; `store` remembers it for this account.
    pub(crate) fn clear_notifications(&mut self, store: &swofty_core::store::Store, cx: &mut Context<Shell>) {
        if !self.data.clear_listed(&mut self.cleared_up_to) {
            return;
        }
        self.read_all_on_server(cx);
        cx.notify();
        let Some(me) = self.data.me.as_ref().filter(|_| !self.mock) else {
            return;
        };
        let mut config = store.config();
        config
            .notices_cleared
            .extend(self.cleared_up_to.clone().map(|c| (me.user.id.clone(), c)));
        if let Err(e) = store.save_config(&config) {
            crate::app::app_log::action("save settings").failed(&e);
        }
    }

    pub(crate) fn accept_request(&mut self, id: &str, cx: &mut Context<Shell>) {
        self.accept(id.to_owned(), cx);
    }

    pub(crate) fn decline_request(&mut self, id: &str, cx: &mut Context<Shell>) {
        self.decline(id.to_owned(), cx);
    }

    /// Turns a room invite down quietly: the inviter is not told.
    pub(crate) fn decline_invite(&mut self, notification: &Notification, cx: &mut Context<Shell>) {
        self.read_notification(&notification.id, cx);
        self.data.notifications.retain(|n| n.id != notification.id);
        if let Some(invite) = notification
            .data
            .get("invite_id")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
        {
            self.turn_down_invite(invite, cx);
        }
    }

    pub(crate) fn mark_all_read(&mut self, cx: &mut Context<Shell>) {
        self.data.mark_all_read();
        self.read_all_on_server(cx);
        cx.notify();
    }

    /// Joins the room a room invite is for, through the normal join by code, and opens its page.
    pub(crate) fn join_invite(
        shell: &mut Shell,
        notification: &Notification,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) {
        shell.social.read_notification(&notification.id, cx);
        let Some((code, kind)) = invite::invited_room(notification) else {
            return;
        };
        if kind == InvitedRoom::SharedCareer {
            shell.social_join_room(code, true, window, cx);
            return;
        }
        shell.show_game_then(GameId::F1_25, window, cx, move |shell, window, cx| {
            shell.join_from_invite(code, kind == InvitedRoom::Coop, window, cx);
        });
    }

    /// Opens the addon comment a notification is about, or for a publishing notification the addon's page, in the
    /// addon's own game: a comment on an F1 Manager 2024 addon opened while F1 25 is on screen shows F1 Manager
    /// 2024 first. When neither the notification nor a catalog the launcher holds says the game, the registry is
    /// asked.
    pub(crate) fn open_comment(
        shell: &mut Shell,
        notification: &Notification,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) {
        let field = |key: &str| {
            notification
                .data
                .get(key)
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        };
        let comment = field("comment_id");
        let (Some(addon), true) = (field("addon"), comment.is_some() || notification.kind.copublish()) else {
            shell.social.read_notification(&notification.id, cx);
            shell.open_page(crate::shell::Page::Browser, cx);
            return;
        };
        let to = Pointed {
            notification: notification.id.clone(),
            addon,
            comment,
        };
        let known = crate::features::comments::known_game(notification, shell.held_catalogs());
        match known {
            Some(game) => Self::open_comment_in(shell, game, to, window, cx),
            None => Self::find_comment_game(shell, to, window, cx),
        }
    }

    /// Shows `game` when another game is on screen, then opens the comment there and marks its notification read;
    /// once the Addon Browser has finished when it is working ([`Shell::show_game_then`]).
    fn open_comment_in(
        shell: &mut Shell,
        game: GameId,
        to: Pointed,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) {
        shell.show_game_then(game, window, cx, move |shell, _, cx| {
            shell.social.read_notification(&to.notification, cx);
            match &to.comment {
                Some(comment) => crate::features::comments::open_comment(shell, &to.addon, comment, cx),
                None => shell.discover_addon(&to.addon, cx),
            }
        });
    }

    /// Asks the registry which game the addon of `to` is for, then opens the comment there; in the game on screen
    /// when the registry doesn't answer.
    fn find_comment_game(shell: &mut Shell, to: Pointed, window: &mut Window, cx: &mut Context<Shell>) {
        let root = shell.store.root.clone();
        let addon = to.addon.clone();
        cx.spawn_in(window, async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move { swofty_core::catalog::fetch_one_as(&root, &addon, None) })
                .await;
            this.update_in(cx, |shell, window, cx| {
                let game = found
                    .ok()
                    .as_ref()
                    .and_then(crate::features::comments::addon_game)
                    .unwrap_or(shell.games.active);
                Self::open_comment_in(shell, game, to, window, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Opens the conversation with the user `user_id` on the Friends page.
    pub(crate) fn open_chat(shell: &mut Shell, user_id: &str, cx: &mut Context<Shell>) {
        let id = user_id.to_owned();
        shell
            .social
            .on_shell(cx, move |s, window, cx| s.dock_open_chat(&id, window, cx));
    }

    /// Runs `f` on the shell with its window once the current update is over, for an action that starts from
    /// the social state but needs the whole shell.
    pub(crate) fn on_shell(
        &self,
        cx: &mut Context<Shell>,
        f: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>) + 'static,
    ) {
        let shell = cx.entity();
        let window = self.window;
        cx.defer(move |cx| {
            window
                .update(cx, |_, window, cx| shell.update(cx, |s, cx| f(s, window, cx)))
                .ok();
        });
    }
}

/// The Friends page.
pub(crate) fn friends_page(shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
    shell.friends_page(window, cx)
}

/// The Profile page.
pub(crate) fn profile_page(shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
    profile::render(shell, window, cx)
}

/// Whether a debug build fills the social screens with made-up people instead of asking the server.
pub(crate) fn mock() -> bool {
    cfg!(debug_assertions) && std::env::var_os("SWOFTY_SOCIAL_MOCK").is_some()
}

/// The signed-in player's client for the social API.
pub(crate) fn client(shell: &Shell) -> Option<Client> {
    shell.account.session.as_ref().map(|s| Client::new(&s.token))
}

/// The dialogs the Friends page opens over the whole window.
pub(crate) fn overlay(shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) -> Option<AnyElement> {
    shell.social_overlay(window, cx)
}
