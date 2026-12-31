//! The launcher API for add-ons: one dispatch of add-on id, method and params, used by the helper programs the launcher
//! starts. It knows no game and draws nothing: the launcher gives it a [`Social`]. Names, texts, join data and params are
//! never logged.

pub mod browser;
mod limits;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};
use std::time::Instant;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use swofty_addon::helper::HostCall;
use swofty_addon::launcher::LauncherUser;
use swofty_addon::social::{
    ActivityJoin, AddonInvite, AnsweredInvite, ApiError, ErrorCode, LauncherInfo, METHODS, Player,
    PlayerPresence, SentInvite,
};

use crate::social::{AddonActivity, Status, UserCard};
use crate::time::now_secs;
use limits::{ACTIVITY_EVERY, Limits};

/// What an add-on's Friends switch is before the player touches it.
pub const FRIENDS_DEFAULT: bool = true;
const TEXT_CHARS: usize = 80;
const JOIN_BYTES: usize = 512;
/// The name of someone whose card has none. Never the handle, which names the same person to every add-on.
const NO_NAME: &str = "Player";
/// Seconds an add-on waits while the launcher still reads its files.
const CHECKING_WAIT: u64 = 2;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Reach {
    #[default]
    SignedOut,
    Unavailable,
    Ready,
}

/// An invite from an add-on as the server told the launcher.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Invited {
    pub id: String,
    pub from: UserCard,
    pub addon: String,
    pub join: String,
    pub text: String,
    pub at: i64,
    /// Unix seconds; past it the invite is gone.
    pub expires_at: Option<i64>,
}

/// What the launcher already holds about the player's friends.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Snapshot {
    pub reach: Reach,
    pub user: Option<LauncherUser>,
    /// Friends for add-ons are on, here and on the server.
    pub addon_social: bool,
    pub friends: Vec<UserCard>,
    pub invites: Vec<Invited>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Friends,
    Profile,
    Chat,
}

/// The launcher's side of the API. Every call may come from any thread.
pub trait Social: Send + Sync {
    fn snapshot(&self) -> Arc<Snapshot>;
    /// Whether this add-on is one the Addon Browser lists, as installed from there ([`browser::look`]); none until the
    /// launcher has looked, which it never does on this call.
    fn listing(&self, addon: &str) -> Option<bool>;
    /// Whether this add-on's Friends switch is on, as it is until the player turns it off.
    fn friends_allowed(&self, addon: &str) -> bool;
    /// The add-on asked for something behind the switch: the launcher looks where it is from, and its page shows the
    /// switch if that is the Addon Browser.
    fn asked(&self, addon: &str);
    fn send_invite(
        &self,
        to: &str,
        game: &str,
        addon: &str,
        join: &str,
        text: &str,
    ) -> Result<String, ApiError>;
    fn answer_invite(&self, id: &str, accept: bool);
    fn open(&self, page: Page, id: Option<String>);
}

/// Who is calling, as the launcher knows it rather than as the add-on says.
#[derive(Debug, Clone, Copy)]
pub struct Caller<'a> {
    pub addon: &'a str,
    pub game: &'a str,
    /// The player's own act asked for this call.
    pub by_player: bool,
}

/// A helper's host call through the same dispatch; an error goes back as the JSON of its code and message.
pub(crate) fn host(api: &Api, caller: Caller<'_>, call: &HostCall) -> Result<Value, String> {
    let text = |e: ApiError| serde_json::to_string(&e).unwrap_or_default();
    let message =
        serde_json::to_value(call).map_err(|e| text(ApiError::new(ErrorCode::Failed, e.to_string())))?;
    let method = message["method"].as_str().unwrap_or_default();
    api.call(caller, method, &message["params"]).map_err(text)
}

#[derive(Debug, Clone)]
struct Set {
    game: String,
    activity: AddonActivity,
    order: u64,
}

#[derive(Debug, Default)]
struct Shown {
    now: Option<Set>,
    next: Option<Set>,
    since: Option<Instant>,
}

#[derive(Debug, Default)]
struct State {
    limits: Limits,
    activity: BTreeMap<String, Shown>,
    answered: HashSet<String>,
    /// Add-on ids and texts the server turned down, which are not sent again.
    refused: HashSet<(String, String)>,
    order: u64,
}

pub struct Api {
    social: Arc<dyn Social>,
    root: PathBuf,
    secret: [u8; 32],
    state: Mutex<State>,
}

static CURRENT: RwLock<Option<Arc<Api>>> = RwLock::new(None);

/// Makes `api` the one helper programs and the activity report use.
pub fn install(api: Arc<Api>) {
    *CURRENT.write().unwrap_or_else(|e| e.into_inner()) = Some(api);
}

/// The running launcher's API; none in the command line tool.
pub fn current() -> Option<Arc<Api>> {
    CURRENT.read().unwrap_or_else(|e| e.into_inner()).clone()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn random() -> std::io::Result<[u8; 32]> {
    let mut bytes = [0; 32];
    aws_lc_rs::rand::fill(&mut bytes).map_err(|_| std::io::Error::other("no random bytes"))?;
    Ok(bytes)
}

/// Writes a file only the player's own user can read.
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let temp = path.with_extension("new");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(&temp)?.write_all(bytes)?;
    std::fs::rename(&temp, path)
}

fn secret(root: &Path) -> std::io::Result<[u8; 32]> {
    let dir = root.join("launcher-api");
    let file = dir.join("secret");
    if let Some(kept) = std::fs::read(&file)
        .ok()
        .and_then(|b| <[u8; 32]>::try_from(b).ok())
    {
        return Ok(kept);
    }
    let fresh = random()?;
    std::fs::create_dir_all(&dir)?;
    write_private(&file, &fresh)?;
    Ok(fresh)
}

fn refused(message: &str) -> ApiError {
    ApiError::new(ErrorCode::Refused, message)
}

fn busy(wait: u64) -> ApiError {
    ApiError {
        retry_after: Some(wait),
        ..ApiError::new(ErrorCode::Busy, "too many calls, try again later")
    }
}

fn param<T: DeserializeOwned>(params: &Value, name: &str) -> Result<T, ApiError> {
    serde_json::from_value(params.get(name).cloned().unwrap_or(Value::Null))
        .map_err(|_| refused(&format!("bad {name}")))
}

fn line(text: &str) -> Result<(), ApiError> {
    match text.chars().count() <= TEXT_CHARS && !text.chars().any(char::is_control) {
        true => Ok(()),
        false => Err(refused("text is one line of at most 80 characters")),
    }
}

fn join_data(join: &str) -> Result<(), ApiError> {
    match !join.is_empty() && join.len() <= JOIN_BYTES {
        true => Ok(()),
        false => Err(refused("join is 1 to 512 bytes")),
    }
}

fn answer(value: impl Serialize) -> Result<Value, ApiError> {
    serde_json::to_value(value).map_err(|e| ApiError::new(ErrorCode::Failed, e.to_string()))
}

/// A picture URL only when it names no account: Discord's carry the account id.
fn picture(card: &UserCard) -> Option<String> {
    let url = card.avatar.as_ref()?;
    let names_someone = url.contains("discord")
        || (!card.id.is_empty() && url.contains(&card.id))
        || url
            .split(|c: char| !c.is_ascii_digit())
            .any(|run| run.len() >= 15);
    (!names_someone).then(|| url.clone())
}

fn status(status: Status) -> &'static str {
    match status {
        Status::Online => "online",
        Status::Away => "away",
        Status::Dnd => "dnd",
        Status::Invisible | Status::Offline => "offline",
    }
}

fn online(card: &UserCard) -> bool {
    card.presence
        .as_ref()
        .is_some_and(|p| matches!(p.status, Status::Online | Status::Away | Status::Dnd))
}

impl Api {
    pub fn new(root: &Path, social: Arc<dyn Social>) -> std::io::Result<Self> {
        Ok(Self {
            social,
            root: root.to_path_buf(),
            secret: secret(root)?,
            state: Mutex::default(),
        })
    }

    pub fn data_root(&self) -> &Path {
        &self.root
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The id `addon` knows the account `account` by.
    pub fn opaque_id(&self, addon: &str, account: &str) -> String {
        use aws_lc_rs::hmac;
        let key = hmac::Key::new(hmac::HMAC_SHA256, &self.secret);
        let tag = hmac::sign(&key, format!("{addon}\0{account}").as_bytes());
        hex(&tag.as_ref()[..16])
    }

    fn player(&self, addon: &str, card: &UserCard, friend: bool) -> Player {
        let presence = card.presence.as_ref().filter(|_| friend).map(|p| {
            let activity = p.activity.as_ref();
            PlayerPresence {
                status: status(p.status).into(),
                text: activity.map_or_else(String::new, |a| a.text.clone()),
                game: activity.and_then(|a| a.game.clone()),
                since: p.since,
                join: activity
                    .and_then(|a| a.addon.as_ref())
                    .filter(|a| a.id == addon)
                    .and_then(|a| a.join.clone())
                    .map(|data| ActivityJoin {
                        addon: addon.into(),
                        data,
                    }),
            }
        });
        Player {
            id: self.opaque_id(addon, &card.id),
            name: match card.name.is_empty() {
                true => NO_NAME.to_owned(),
                false => card.name.clone(),
            },
            avatar_url: picture(card),
            friend,
            presence,
        }
    }

    fn friends(&self, addon: &str, snapshot: &Snapshot) -> Vec<Player> {
        let mut friends: Vec<&UserCard> = snapshot.friends.iter().collect();
        friends.sort_by_key(|f| (!online(f), f.name.to_lowercase()));
        friends.into_iter().map(|f| self.player(addon, f, true)).collect()
    }

    /// The account behind an opaque id: yourself or a friend.
    fn account(&self, addon: &str, id: &str, snapshot: &Snapshot) -> Option<String> {
        let me = snapshot.user.as_ref().and_then(|u| u.id.as_deref());
        me.into_iter()
            .chain(snapshot.friends.iter().map(|f| f.id.as_str()))
            .find(|account| self.opaque_id(addon, account) == id)
            .map(str::to_owned)
    }

    fn invite_of(&self, addon: &str, invited: &Invited) -> AddonInvite {
        AddonInvite {
            id: invited.id.clone(),
            from: self.player(addon, &invited.from, true),
            join: invited.join.clone(),
            text: invited.text.clone(),
            at: invited.at,
        }
    }

    fn open_invites<'a>(&self, addon: &str, snapshot: &'a Snapshot) -> Vec<&'a Invited> {
        let state = self.state();
        snapshot
            .invites
            .iter()
            .filter(|i| i.addon == addon && !state.answered.contains(&i.id))
            .filter(|i| i.expires_at.is_none_or(|at| at > now_secs()))
            .collect()
    }

    pub fn call(&self, caller: Caller<'_>, method: &str, params: &Value) -> Result<Value, ApiError> {
        self.call_at(caller, method, params, Instant::now())
    }

    fn call_at(
        &self,
        caller: Caller<'_>,
        method: &str,
        params: &Value,
        now: Instant,
    ) -> Result<Value, ApiError> {
        if !METHODS.contains(&method) {
            return Err(ApiError::new(ErrorCode::Unavailable, "no such call"));
        }
        let addon = caller.addon;
        let snapshot = self.social.snapshot();
        match method {
            "user" => return answer(&snapshot.user),
            "launcher" => {
                return answer(LauncherInfo {
                    version: env!("CARGO_PKG_VERSION").into(),
                    game: caller.game.into(),
                    methods: METHODS.map(String::from).to_vec(),
                    signed_in: snapshot.user.is_some(),
                });
            }
            "clear_activity" => {
                self.state().activity.remove(addon);
                return answer(Value::Null);
            }
            "open" => return self.open(addon, params, &snapshot, now),
            _ => {}
        }
        self.social.asked(addon);
        match self.social.listing(addon) {
            Some(true) => {}
            Some(false) => {
                return Err(ApiError::new(
                    ErrorCode::NotAllowed,
                    "only add-ons installed from the Addon Browser can use friends",
                ));
            }
            None => {
                return Err(ApiError {
                    retry_after: Some(CHECKING_WAIT),
                    ..ApiError::new(ErrorCode::Busy, "the launcher is still checking this add-on")
                });
            }
        }
        if !self.social.friends_allowed(addon) {
            return Err(ApiError::new(
                ErrorCode::NotAllowed,
                "the player turned Friends off for this add-on",
            ));
        }
        match snapshot.reach {
            Reach::SignedOut => return Err(ApiError::new(ErrorCode::SignedOut, "nobody is signed in")),
            Reach::Unavailable => {
                return Err(ApiError::new(ErrorCode::Unavailable, "friends can't be reached"));
            }
            Reach::Ready => {}
        }
        if !snapshot.addon_social {
            return Err(ApiError::new(
                ErrorCode::Unavailable,
                "friends for add-ons are off for now",
            ));
        }
        match method {
            "friends" => answer(self.friends(addon, &snapshot)),
            "player" => {
                let id: String = param(params, "id")?;
                let account = self
                    .account(addon, &id, &snapshot)
                    .ok_or_else(|| refused("not someone you know"))?;
                if let Some(friend) = snapshot.friends.iter().find(|f| f.id == account) {
                    return answer(self.player(addon, friend, true));
                }
                let user = snapshot
                    .user
                    .as_ref()
                    .ok_or_else(|| refused("not someone you know"))?;
                answer(Player {
                    id,
                    name: user.name.clone(),
                    ..Player::default()
                })
            }
            "set_activity" => {
                let text: String = param(params, "text")?;
                let join: Option<String> = param(params, "join")?;
                line(&text)?;
                if text.trim().is_empty() {
                    return Err(refused("text is needed"));
                }
                if self.state().refused.contains(&(addon.to_owned(), text.clone())) {
                    return Err(refused("the server turned this text down"));
                }
                if let Some(join) = &join {
                    join_data(join)?;
                }
                self.set_activity(
                    caller,
                    AddonActivity {
                        id: addon.into(),
                        text,
                        join,
                    },
                    now,
                );
                answer(Value::Null)
            }
            "invite" => {
                if !caller.by_player {
                    return Err(refused("an invite comes from the player's own act"));
                }
                let to: String = param(params, "to")?;
                let join: String = param(params, "join")?;
                let text: Option<String> = param(params, "text")?;
                let text = text.unwrap_or_default();
                line(&text)?;
                join_data(&join)?;
                let account = snapshot
                    .friends
                    .iter()
                    .find(|f| self.opaque_id(addon, &f.id) == to)
                    .ok_or_else(|| refused("only friends can be invited"))?
                    .id
                    .clone();
                self.state().limits.invite(addon, &account, now).map_err(busy)?;
                let id = self
                    .social
                    .send_invite(&account, caller.game, addon, &join, &text)?;
                answer(SentInvite { id })
            }
            "invites" => {
                let open: Vec<AddonInvite> = self
                    .open_invites(addon, &snapshot)
                    .into_iter()
                    .map(|i| self.invite_of(addon, i))
                    .collect();
                answer(open)
            }
            "answer_invite" => {
                let id: String = param(params, "id")?;
                let accept: bool = param(params, "accept")?;
                let join = self
                    .open_invites(addon, &snapshot)
                    .into_iter()
                    .find(|i| i.id == id)
                    .ok_or_else(|| refused("no such invite"))?
                    .join
                    .clone();
                self.state().answered.insert(id.clone());
                self.social.answer_invite(&id, accept);
                answer(AnsweredInvite {
                    join: accept.then_some(join),
                })
            }
            _ => Err(ApiError::new(ErrorCode::Unavailable, "no such call")),
        }
    }

    fn open(
        &self,
        addon: &str,
        params: &Value,
        snapshot: &Snapshot,
        now: Instant,
    ) -> Result<Value, ApiError> {
        let page: String = param(params, "page")?;
        let id: Option<String> = param(params, "id")?;
        let page = match page.as_str() {
            "friends" => Page::Friends,
            "profile" => Page::Profile,
            "chat" => Page::Chat,
            _ => return Err(refused("page is friends, profile or chat")),
        };
        let account = match id {
            Some(id) => Some(
                self.account(addon, &id, snapshot)
                    .ok_or_else(|| refused("not someone you know"))?,
            ),
            None => None,
        };
        let friend = |a: &String| snapshot.friends.iter().any(|f| &f.id == a);
        if page == Page::Chat && !account.as_ref().is_some_and(friend) {
            return Err(refused("chat needs a friend's id"));
        }
        self.state().limits.open(addon, now).map_err(busy)?;
        self.social.open(page, account);
        answer(Value::Null)
    }

    fn set_activity(&self, caller: Caller<'_>, activity: AddonActivity, now: Instant) {
        let mut state = self.state();
        state.order += 1;
        let set = Set {
            game: caller.game.into(),
            activity,
            order: state.order,
        };
        let shown = state.activity.entry(caller.addon.into()).or_default();
        let soon = shown
            .since
            .is_some_and(|at| now.saturating_duration_since(at) < ACTIVITY_EVERY);
        match soon {
            true => shown.next = Some(set),
            false => {
                shown.now = Some(set);
                shown.next = None;
                shown.since = Some(now);
            }
        }
    }

    /// What the activity report carries for `game`: the newest one set by an add-on whose switch is on.
    pub fn activity(&self, game: &str) -> Option<AddonActivity> {
        self.activity_at(game, Instant::now())
    }

    fn activity_at(&self, game: &str, now: Instant) -> Option<AddonActivity> {
        if !self.social.snapshot().addon_social {
            return None;
        }
        let mut state = self.state();
        for shown in state.activity.values_mut() {
            let due = shown
                .since
                .is_none_or(|at| now.saturating_duration_since(at) >= ACTIVITY_EVERY);
            if due && shown.next.is_some() {
                shown.now = shown.next.take();
                shown.since = Some(now);
            }
        }
        state
            .activity
            .iter()
            .filter(|(addon, _)| self.friends_on(addon))
            .filter_map(|(_, shown)| shown.now.as_ref())
            .filter(|set| set.game == game)
            .filter(|set| {
                let text = (set.activity.id.clone(), set.activity.text.clone());
                !state.refused.contains(&text)
            })
            .max_by_key(|set| set.order)
            .map(|set| set.activity.clone())
    }

    /// Stops sending an activity the server turned down.
    pub fn refused_activity(&self, activity: &AddonActivity) {
        let text = (activity.id.clone(), activity.text.clone());
        self.state().refused.insert(text);
    }

    /// Forgets what add-ons set for a game that closed.
    pub fn game_stopped(&self, game: &str) {
        for shown in self.state().activity.values_mut() {
            if shown.now.as_ref().is_some_and(|s| s.game == game) {
                shown.now = None;
            }
            if shown.next.as_ref().is_some_and(|s| s.game == game) {
                shown.next = None;
            }
        }
    }

    fn friends_on(&self, addon: &str) -> bool {
        self.social.listing(addon) == Some(true) && self.social.friends_allowed(addon)
    }
}
