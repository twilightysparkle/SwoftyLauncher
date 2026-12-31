//! The launcher's side of the add-on API (`swofty_core::launcher_api`): what it already holds about friends and the
//! player's Friends switches.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};
use std::time::{Duration, Instant};

use gpui_kit::*;
use swofty_core::addon_social::{ApiError, ErrorCode};
use swofty_core::game::GameId;
use swofty_core::launcher::LauncherUser;
use swofty_core::launcher_api::{
    self, Api, FRIENDS_DEFAULT, Invited, Page as ApiPage, Reach, Snapshot, browser,
};
use swofty_core::online::server::sign_in::Session;
use swofty_core::social::client::{Client, SocialError};
use swofty_core::social::{Notification, NotificationKind};
use swofty_core::time::now_secs;

use super::{Data, Load, Social};
use crate::shell::{Page, Shell};

/// The feature a server lists when it takes add-on activity and invites.
const FEATURE: &str = "addon_social";
/// How long a look at an add-on counts. The next one reads the files again only when one of them changed.
const LOOK_EVERY: Duration = Duration::from_secs(30);
/// The same while a game runs, when a look only compares the file list and the listing.
const LOOK_IN_GAME: Duration = Duration::from_secs(300);
/// `0` turns friends for add-ons off in this launcher, whatever the server says.
const ENV: &str = "SWOFTY_ADDON_FRIENDS";

enum Action {
    Asked(String),
    Answer { id: String, accept: bool },
    Open { page: ApiPage, id: Option<String> },
}

#[derive(Default)]
pub(crate) struct Bridge {
    snapshot: RwLock<Arc<Snapshot>>,
    switches: RwLock<BTreeMap<String, bool>>,
    token: RwLock<Option<String>>,
    actions: Mutex<Vec<Action>>,
    /// The launcher's data folder, once the API runs.
    root: RwLock<Option<PathBuf>>,
    /// What the last look at each add-on found, and when that was; none when its files couldn't be read then because a
    /// game ran.
    looked: RwLock<BTreeMap<String, (Option<browser::Looked>, Instant)>>,
    /// The add-ons that asked and have no switch yet.
    asking: Mutex<BTreeSet<String>>,
    looking: AtomicBool,
    /// A game runs or starts, so no add-on's files are read.
    playing: AtomicBool,
}

impl Bridge {
    fn actions(&self) -> MutexGuard<'_, Vec<Action>> {
        self.actions.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn token(&self) -> Option<String> {
        self.token.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub(crate) fn set_switches(&self, switches: BTreeMap<String, bool>) {
        *self.switches.write().unwrap_or_else(|e| e.into_inner()) = switches;
    }

    fn set_root(&self, root: &Path) {
        *self.root.write().unwrap_or_else(|e| e.into_inner()) = Some(root.to_path_buf());
    }

    fn asking(&self) -> MutexGuard<'_, BTreeSet<String>> {
        self.asking.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Looks up whether `addon` is the Addon Browser's. It may read the add-on's files, so never on the UI thread nor on
    /// an add-on's call; while a game runs it doesn't.
    fn look_up(&self, addon: &str) {
        let root = self.root.read().unwrap_or_else(|e| e.into_inner()).clone();
        let Some(root) = root else { return };
        let before = {
            let all = self.looked.read().unwrap_or_else(|e| e.into_inner());
            all.get(addon).and_then(|(looked, _)| looked.clone())
        };
        let may_read = !self.playing.load(Ordering::Acquire);
        let found = browser::look(&root, addon, before.as_ref(), may_read);
        let listed = found.as_ref().is_some_and(|l| l.listed);
        self.looked
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(addon.to_owned(), (found, Instant::now()));
        if listed && self.asking().remove(addon) {
            self.actions().push(Action::Asked(addon.to_owned()));
        }
    }

    /// The add-ons that can ask, `plugins` being those with a launcher plugin, whose last look is too old.
    /// Looking before they ask spares them the wait, above all when they first ask while a game runs.
    fn to_look_up(&self, plugins: Vec<String>) -> Vec<String> {
        let mut ids: BTreeSet<String> = self.asking().clone();
        ids.extend(plugins);
        ids.extend(
            self.switches
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .keys()
                .cloned(),
        );
        let looked = self.looked.read().unwrap_or_else(|e| e.into_inner());
        let playing = self.playing.load(Ordering::Acquire);
        let every = if playing { LOOK_IN_GAME } else { LOOK_EVERY };
        ids.retain(|id| {
            looked
                .get(id)
                .is_none_or(|(found, at)| at.elapsed() >= every || (found.is_none() && !playing))
        });
        ids.into_iter().collect()
    }
}

impl launcher_api::Social for Bridge {
    fn snapshot(&self) -> Arc<Snapshot> {
        self.snapshot.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn listing(&self, addon: &str) -> Option<bool> {
        self.looked
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(addon)
            .and_then(|(looked, _)| looked.as_ref())
            .map(|looked| looked.listed)
    }

    fn friends_allowed(&self, addon: &str) -> bool {
        let switches = self.switches.read().unwrap_or_else(|e| e.into_inner());
        switches.get(addon).copied().unwrap_or(FRIENDS_DEFAULT)
    }

    fn asked(&self, addon: &str) {
        let known = self
            .switches
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(addon);
        if known {
            return;
        }
        if self.listing(addon) == Some(true) {
            self.actions().push(Action::Asked(addon.to_owned()));
        } else {
            self.asking().insert(addon.to_owned());
        }
    }

    fn send_invite(
        &self,
        to: &str,
        game: &str,
        addon: &str,
        join: &str,
        text: &str,
    ) -> Result<String, ApiError> {
        let token = self
            .token()
            .ok_or_else(|| ApiError::new(ErrorCode::SignedOut, "nobody is signed in"))?;
        Client::new(&token)
            .addon_invite(to, game, addon, join, text)
            .map_err(|e| {
                let code = match (&e, e.status()) {
                    (SocialError::Unavailable, _) => ErrorCode::Unavailable,
                    (_, 429) => ErrorCode::Busy,
                    (_, 400 | 403 | 422) => ErrorCode::Refused,
                    _ => ErrorCode::Unavailable,
                };
                let mut error = ApiError::new(code, "the invite was not sent");
                error.retry_after = (code == ErrorCode::Busy).then_some(30);
                error
            })
    }

    fn answer_invite(&self, id: &str, accept: bool) {
        self.actions().push(Action::Answer {
            id: id.to_owned(),
            accept,
        });
    }

    fn open(&self, page: ApiPage, id: Option<String>) {
        self.actions().push(Action::Open { page, id });
    }
}

fn invited(n: &Notification, now: i64) -> Option<Invited> {
    if n.kind != NotificationKind::AddonInvite || n.data["expires_at"].as_i64().is_some_and(|at| at <= now) {
        return None;
    }
    let addon = &n.data["addon"];
    Some(Invited {
        id: n.data["invite_id"].as_str()?.to_owned(),
        from: n.actor.clone()?,
        addon: addon["id"].as_str()?.to_owned(),
        join: addon["join"].as_str()?.to_owned(),
        text: addon["text"].as_str().unwrap_or_default().to_owned(),
        at: n.at,
        expires_at: n.data["expires_at"].as_i64(),
    })
}

/// The signed-in player as `user` gives them: never the token or the email.
fn launcher_user(session: &Session) -> LauncherUser {
    LauncherUser {
        id: session.id.clone(),
        name: session.name.clone(),
        avatar_url: session.avatar.clone(),
    }
}

/// What the API may see of the social data: friends and add-on invites, without anyone blocked. Requests, messages, room
/// chat and the people met in rooms are left out.
fn held(data: &Data, now: i64) -> Snapshot {
    let blocked = |id: &str| data.blocked.iter().any(|b| b.id == id);
    Snapshot {
        friends: data
            .friends
            .iter()
            .map(|f| f.user.clone())
            .filter(|u| !blocked(&u.id))
            .collect(),
        invites: data
            .notifications
            .iter()
            .filter_map(|n| invited(n, now))
            .filter(|i| !blocked(&i.from.id))
            .collect(),
        ..Snapshot::default()
    }
}

/// Whether friends for add-ons are on: the server takes them and this launcher isn't told otherwise.
fn offered(features: &[String], env: Option<&str>) -> bool {
    env != Some("0") && features.iter().any(|f| f == FEATURE)
}

impl Shell {
    fn addon_snapshot(&self) -> Snapshot {
        let social = &self.social;
        Snapshot {
            reach: match (&social.load, social.offline) {
                (Load::Off | Load::Banned(_), _) => Reach::SignedOut,
                (Load::Ready, false) => Reach::Ready,
                _ => Reach::Unavailable,
            },
            user: self.account.session.as_ref().map(launcher_user),
            addon_social: offered(&social.data.features, std::env::var(ENV).ok().as_deref()),
            ..held(&social.data, now_secs())
        }
    }

    /// Whether the player turned `addon`'s Friends switch on; none until the add-on is known to use it, and none for
    /// one that isn't the Addon Browser's.
    pub(crate) fn addon_friends(&self, addon: &str) -> Option<bool> {
        (launcher_api::Social::listing(&*self.social.addon_bridge, addon) == Some(true))
            .then(|| self.store.config().addon_friends.get(addon).copied())
            .flatten()
    }

    pub(crate) fn set_addon_friends(&mut self, addon: &str, on: bool, cx: &mut Context<Self>) {
        let mut config = self.store.config();
        config.addon_friends.insert(addon.to_owned(), on);
        self.social
            .addon_bridge
            .set_switches(config.addon_friends.clone());
        if let Err(e) = self.store.save_config(&config) {
            crate::app::app_log::action("save settings").failed(&e);
        }
        cx.notify();
    }

    fn addon_actions(&mut self, cx: &mut Context<Self>) {
        let actions = std::mem::take(&mut *self.social.addon_bridge.actions());
        for action in actions {
            match action {
                Action::Asked(addon) => {
                    if !self.store.config().addon_friends.contains_key(&addon) {
                        self.set_addon_friends(&addon, FRIENDS_DEFAULT, cx);
                    }
                }
                Action::Answer { id, accept } => {
                    let notification = self
                        .social
                        .data
                        .notifications
                        .iter()
                        .find(|n| n.data["invite_id"].as_str() == Some(id.as_str()))
                        .cloned();
                    if let Some(n) = notification {
                        match accept {
                            true => self.social.read_notification(&n.id, cx),
                            false => self.social.decline_invite(&n, cx),
                        }
                    }
                }
                Action::Open { page, id } => {
                    self.social.on_shell(cx, |_, window, _| window.activate_window());
                    match (page, id) {
                        (ApiPage::Friends, _) => self.open_page(Page::Friends, cx),
                        (ApiPage::Chat, Some(id)) => Social::open_chat(self, &id, cx),
                        (ApiPage::Profile, Some(id)) => self.social_view_profile(&id, cx),
                        (ApiPage::Profile, None) => self.open_profile(None, cx),
                        (ApiPage::Chat, None) => {}
                    }
                }
            }
        }
    }

    /// Keeps the add-on API up to date with what the launcher holds, once a second.
    pub(crate) fn addon_api_ticker(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            let mut played: Vec<GameId> = Vec::new();
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let Ok((bridge, playing, plugins)) = this.update(cx, |shell, cx| {
                    let bridge = shell.social.addon_bridge.clone();
                    if launcher_api::current().is_none() {
                        bridge.set_switches(shell.store.config().addon_friends);
                        bridge.set_root(&shell.store.root);
                        match Api::new(&shell.store.root, bridge.clone()) {
                            Ok(api) => launcher_api::install(Arc::new(api)),
                            Err(e) => crate::app::app_log::action("start the add-on API").failed(&e),
                        }
                    }
                    let token = shell.social.token.clone().filter(|_| !shell.social.mock);
                    *bridge.token.write().unwrap_or_else(|e| e.into_inner()) = token;
                    let snapshot = Arc::new(shell.addon_snapshot());
                    let on = snapshot.addon_social;
                    *bridge.snapshot.write().unwrap_or_else(|e| e.into_inner()) = snapshot;
                    shell.addon_actions(cx);
                    let plugins: Vec<String> = shell
                        .library
                        .addons
                        .iter()
                        .filter(|a| on && a.manifest.launcher.is_some())
                        .map(|a| a.manifest.id.clone())
                        .collect();
                    (bridge, shell.addon_games_running(), plugins)
                }) else {
                    break;
                };
                if let Some(api) = launcher_api::current() {
                    for closed in played.iter().filter(|g| !playing.contains(g)) {
                        api.game_stopped(closed.id());
                    }
                }
                bridge.playing.store(!playing.is_empty(), Ordering::Release);
                played = playing;
                let due = bridge.to_look_up(plugins);
                if due.is_empty() || bridge.looking.swap(true, Ordering::AcqRel) {
                    continue;
                }
                let this = this.clone();
                cx.spawn(async move |cx| {
                    let looks = bridge.clone();
                    cx.background_executor()
                        .spawn(async move { due.iter().for_each(|id| looks.look_up(id)) })
                        .await;
                    bridge.looking.store(false, Ordering::Release);
                    this.update(cx, |_, cx| cx.notify()).ok();
                })
                .detach();
            }
        })
    }

    /// The games that run or that the launcher is starting.
    fn addon_games_running(&self) -> Vec<GameId> {
        let f1_25 = self.launching.launch.is_some() || !self.game.processes.is_empty();
        [
            (GameId::F1_25, f1_25),
            (GameId::F1Manager24, self.manager_running()),
        ]
        .into_iter()
        .filter_map(|(game, runs)| runs.then_some(game))
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use swofty_core::online::server::sign_in::Session;
    use swofty_core::social::Notification;

    // Named one by one: a glob would bring in gpui's own `test` attribute.
    use std::time::Instant;

    use swofty_core::launcher_api::Social as _;

    use super::{Action, Bridge, Data, FEATURE, Ordering, browser, held, invited, launcher_user, offered};

    fn read<T: serde::de::DeserializeOwned>(value: serde_json::Value) -> T {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn requests_messages_room_chat_and_blocked_people_stay_in_the_launcher() {
        let card = |id: &str| json!({ "id": id, "name": id });
        let mut data = Data {
            friends: vec![read(card("friend")), read(card("BLOCKED-friend"))],
            blocked: vec![read(card("BLOCKED-friend"))],
            incoming: vec![read(json!({ "id": "r1", "user": card("REQUEST-in") }))],
            outgoing: vec![read(json!({ "id": "r2", "user": card("REQUEST-out") }))],
            ..Data::default()
        };
        data.conversation("friend").add(read(
            json!({ "id": "m1", "from": "friend", "body": "MESSAGE-direct" }),
        ));
        data.room_chat.insert(
            "ROOM-code".into(),
            vec![read(json!({ "id": "c1", "body": "MESSAGE-room" }))],
        );
        data.notifications = vec![read(json!({
            "id": "n1", "kind": "addon_invite", "actor": card("BLOCKED-friend"),
            "data": { "invite_id": "i1", "addon": { "id": "you.mine", "join": "BLOCKED-join" } }
        }))];
        let seen = format!("{:?}", held(&data, 0));
        for private in ["BLOCKED", "REQUEST", "MESSAGE", "ROOM"] {
            assert!(!seen.contains(private), "{private}");
        }
        assert!(seen.contains("friend"));
    }

    #[test]
    fn the_session_token_and_email_stay_in_the_launcher() {
        let session: Session = read(json!({
            "token": "SECRET-token", "name": "Me", "allowed": true, "email": "SECRET@example.org"
        }));
        assert!(!format!("{:?}", launcher_user(&session)).contains("SECRET"));
    }

    #[test]
    fn an_addon_that_is_not_the_browsers_gets_no_switch_and_is_looked_up_again() {
        let bridge = Bridge::default();
        bridge.asked("you.mine");
        assert_eq!(
            bridge.listing("you.mine"),
            None,
            "the call itself looks at nothing"
        );
        assert!(bridge.actions().is_empty());
        assert_eq!(bridge.to_look_up(Vec::new()), ["you.mine"]);
        let plugins = vec!["a.plugin".to_owned()];
        assert_eq!(
            bridge.to_look_up(plugins),
            ["a.plugin", "you.mine"],
            "one with a launcher plugin is looked at before it asks"
        );
        let found = |listed| {
            let mut looked = browser::Looked::default();
            looked.listed = listed;
            let mut all = bridge.looked.write().unwrap();
            all.insert("you.mine".into(), (Some(looked), Instant::now()));
        };
        found(false);
        bridge.asked("you.mine");
        assert_eq!(bridge.listing("you.mine"), Some(false));
        assert!(bridge.actions().is_empty() && bridge.to_look_up(Vec::new()).is_empty());
        found(true);
        bridge.asked("you.mine");
        assert!(matches!(&bridge.actions()[..], [Action::Asked(id)] if id == "you.mine"));
        assert!(bridge.friends_allowed("you.mine"));
    }

    #[test]
    fn an_addon_whose_files_wait_for_the_game_is_not_looked_at_every_second() {
        let bridge = Bridge::default();
        bridge.asked("you.mine");
        bridge.playing.store(true, Ordering::Release);
        assert_eq!(bridge.to_look_up(Vec::new()), ["you.mine"]);
        let refused = (None, Instant::now());
        bridge.looked.write().unwrap().insert("you.mine".into(), refused);
        assert_eq!(bridge.listing("you.mine"), None, "it still has to wait");
        assert!(bridge.to_look_up(Vec::new()).is_empty());
        bridge.playing.store(false, Ordering::Release);
        assert_eq!(
            bridge.to_look_up(Vec::new()),
            ["you.mine"],
            "at once after the game"
        );
    }

    #[test]
    fn friends_need_the_servers_word_and_can_be_turned_off_here() {
        let features = [FEATURE.to_owned()];
        assert!(offered(&features, None) && offered(&features, Some("1")));
        assert!(!offered(&features, Some("0")) && !offered(&[], None));
    }

    #[test]
    fn an_expired_invite_is_never_taken_up() {
        let n: Notification = read(json!({
            "id": "n1", "kind": "addon_invite", "actor": { "id": "friend" },
            "data": { "invite_id": "i1", "expires_at": 10, "addon": { "id": "you.mine", "join": "j" } }
        }));
        assert!(invited(&n, 9).is_some());
        assert!(invited(&n, 10).is_none());
    }
}
