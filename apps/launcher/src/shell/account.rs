use crate::shell::notices::Notification;
use gpui_kit::*;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use swofty_core::online::server::api::{Api, ApiError};
use swofty_core::online::server::sign_in::{self, Ban, Refreshed, Session, SignInError};
use swofty_core::online::server::support::{Moved, tier_name};
use swofty_i18n::{tr, trf};

use super::Shell;
use super::account_checks::Checks;
use super::host::{Host, Hosted};

/// How often it is looked at whether a check of the account is due.
const CHECK_TICK: Duration = Duration::from_secs(2);

#[derive(Default)]
pub(crate) struct Account {
    pub(crate) session: Option<Session>,
    pub(crate) busy: bool,
    pub(crate) ban: Option<Ban>,
    pub(crate) toasts: Vec<Notification>,
    pub(crate) avatar: Option<Arc<Image>>,
    pub(crate) avatar_link: Option<String>,
    pub(crate) picture_busy: bool,
    pub(crate) checks: Checks,
}

impl crate::shell::Shell {
    pub(crate) fn player_display_name(&self) -> Option<String> {
        self.account
            .session
            .as_ref()
            .and_then(|s| self.social.profile_name(&s.token))
            .map(str::to_owned)
            .or_else(|| self.account.display_name())
    }
}

impl Account {
    pub(crate) fn allowed(&self) -> bool {
        self.session.as_ref().is_some_and(|m| m.allowed)
    }

    /// Whether the server cleared this account for co-op rooms.
    pub(crate) fn coop(&self) -> bool {
        self.session.as_ref().is_some_and(|m| m.coop)
    }

    pub(crate) fn display_name(&self) -> Option<String> {
        self.session.as_ref().map(|s| s.name.clone()).or_else(|| {
            cfg!(debug_assertions)
                .then(|| std::env::var("SWOFTY_FAKE_SIGNED_IN").ok())
                .flatten()
        })
    }

    /// Turns signing in or out away while the game runs, with a toast saying why.
    pub(crate) fn locked_while(&mut self, game_busy: bool) -> bool {
        match account_guard(game_busy) {
            Ok(()) => false,
            Err(why) => {
                self.toasts.push(Notification::warning(why));
                true
            }
        }
    }

    pub(crate) fn sign_in_failed(&mut self, e: impl std::fmt::Display) {
        self.toasts
            .push(Notification::error(trf!("Sign-in failed: {e}", e = e)));
    }

    /// Takes the result of a browser sign-in. True when a session started.
    pub(crate) fn finish_sign_in(&mut self, result: Result<Session, SignInError>, data: &Path) -> bool {
        self.busy = false;
        match result {
            Ok(session) => {
                self.toasts.push(Notification::success(trf!(
                    "Signed in as {name}",
                    name = session.name
                )));
                if session.allowed {
                    self.toasts.push(Notification::success(tr(
                        "Your account has been granted access to: Multiplayer",
                    )));
                }
                if session.allowed || session.coop {
                    swofty_core::online::multiplayer::client::load_in_background(data, &session.token);
                }
                self.session = Some(session);
                true
            }
            Err(SignInError::Banned(ban)) => {
                self.ban = Some(ban);
                false
            }
            Err(e) => {
                self.sign_in_failed(e);
                false
            }
        }
    }

    /// Takes what moving an email account's payments to its new Discord sign-in did.
    pub(crate) fn take_move(&mut self, moved: Option<Result<Moved, ApiError>>) {
        match moved {
            Some(Ok(m)) if m.moved > 0 => self.toasts.push(Notification::success(trf!(
                "Your {tier} moved to your Discord account",
                tier = tier_name(m.tier.as_deref().unwrap_or_default())
            ))),
            Some(Err(e)) => self.toasts.push(Notification::error(trf!(
                "Your payment did not move to Discord: {e}. Log in with your email account again and retry, or ask in #f1-help.",
                e = e.message
            ))),
            _ => {}
        }
    }

    /// Takes a refreshed session, or none when it has gone. True when one is still signed in.
    pub(crate) fn take_refresh(
        &mut self,
        refreshed: Option<Session>,
        was_allowed: bool,
        data: &Path,
    ) -> bool {
        match refreshed {
            Some(session) => {
                let gained = session.allowed && !was_allowed;
                let was_rooms = was_allowed || self.coop();
                let rooms = session.allowed || session.coop;
                if gained || (rooms && !was_rooms) {
                    swofty_core::online::multiplayer::client::forget_failure();
                }
                if rooms {
                    swofty_core::online::multiplayer::client::load_in_background(data, &session.token);
                }
                self.session = Some(session);
                if gained {
                    self.toasts.push(Notification::success(tr(
                        "Your account has been granted access to: Multiplayer",
                    )));
                }
                true
            }
            None => {
                self.session = None;
                self.clear_avatar(data);
                false
            }
        }
    }

    fn clear_avatar(&mut self, data: &Path) {
        self.avatar = None;
        self.avatar_link = None;
        crate::services::avatar::forget(data);
    }
}

/// What the account borrows from the shell: the data folder, and whether the game is busy.
pub(crate) struct AccountNeeds<'a> {
    pub(crate) data: &'a Path,
    pub(crate) game_busy: bool,
    /// The player isn't looking at the launcher ([`Shell::away`]).
    pub(crate) away: bool,
    /// They look at the page that says they have no access ([`Shell::access_page_open`]).
    pub(crate) waiting: bool,
}

/// What the shell follows when the account changes.
pub(crate) enum AccountChange {
    /// Who is signed in changed, or their session was refreshed.
    Session,
    /// Signed out or banned, which also leaves the online session.
    Left,
}

impl Hosted for Account {
    type Needs<'a> = AccountNeeds<'a>;
    type Change = AccountChange;
}

impl Account {
    pub(crate) fn sign_in<H: Host<Self>>(host: &mut H, cx: &mut Context<H>) {
        let (account, needs) = host.split();
        if account.busy || account.session.is_some() {
            return;
        }
        if account.locked_while(needs.game_busy) {
            cx.notify();
            return;
        }
        let (pending, url) = match sign_in::begin() {
            Ok(v) => v,
            Err(e) => {
                account.sign_in_failed(e);
                cx.notify();
                return;
            }
        };
        account.busy = true;
        cx.open_url(&url);
        let dir = needs.data.to_path_buf();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { pending.wait(&dir) })
                .await;
            this.update(cx, |host, cx| {
                let (account, needs) = host.split();
                if account.finish_sign_in(result, needs.data) {
                    Self::sync_avatar(host, cx);
                    host.changed(AccountChange::Session, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Signs an email account in with Discord instead and moves what it paid to the Discord account, since Supporter
    /// perks are Discord roles. The email account's session ends once its payments moved.
    pub(crate) fn move_to_discord<H: Host<Self>>(host: &mut H, cx: &mut Context<H>) {
        let (account, needs) = host.split();
        let Some(old) = account.session.clone().filter(Session::is_email) else {
            return;
        };
        if account.busy || account.locked_while(needs.game_busy) {
            cx.notify();
            return;
        }
        let (pending, url) = match sign_in::begin() {
            Ok(v) => v,
            Err(e) => {
                account.sign_in_failed(e);
                cx.notify();
                return;
            }
        };
        account.busy = true;
        cx.open_url(&url);
        let dir = needs.data.to_path_buf();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { pending.wait(&dir) })
                .await;
            let moved = match &result {
                Ok(new) if !new.is_email() => {
                    let api = Api::new(&new.token);
                    Some(
                        cx.background_executor()
                            .spawn(async move {
                                let moved = api.support_move(&old.token);
                                if moved.is_ok() {
                                    sign_in::end_on_server(&old);
                                }
                                moved
                            })
                            .await,
                    )
                }
                _ => None,
            };
            this.update(cx, |host, cx| {
                let (account, needs) = host.split();
                if account.finish_sign_in(result, needs.data) {
                    account.take_move(moved);
                    Self::sync_avatar(host, cx);
                    host.changed(AccountChange::Session, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn sign_out<H: Host<Self>>(host: &mut H, cx: &mut Context<H>) {
        let (account, needs) = host.split();
        if account.busy || (account.session.is_some() && account.locked_while(needs.game_busy)) {
            cx.notify();
            return;
        }
        let Some(session) = account.session.take() else {
            return;
        };
        sign_in::forget_local(needs.data, &session);
        account.clear_avatar(needs.data);
        host.changed(AccountChange::Left, cx);
        let name = session.name.clone();
        cx.background_executor()
            .spawn(async move { sign_in::end_on_server(&session) })
            .detach();
        host.split()
            .0
            .toasts
            .push(Notification::info(trf!("Signed out {name}", name = name)));
        cx.notify();
    }

    pub(crate) fn apply_check<H: Host<Self>>(
        host: &mut H,
        checked: Refreshed,
        was_allowed: bool,
        cx: &mut Context<H>,
    ) {
        match checked {
            Refreshed::Session(session) => Self::apply_refresh(host, Some(session), was_allowed, cx),
            Refreshed::Gone => Self::apply_refresh(host, None, was_allowed, cx),
            Refreshed::Banned(ban) => {
                host.split().0.ban = Some(ban);
                Self::apply_refresh(host, None, was_allowed, cx);
            }
        }
    }

    fn apply_refresh<H: Host<Self>>(
        host: &mut H,
        refreshed: Option<Session>,
        was_allowed: bool,
        cx: &mut Context<H>,
    ) {
        let (account, needs) = host.split();
        if account.take_refresh(refreshed, was_allowed, needs.data) {
            Self::sync_avatar(host, cx);
            host.changed(AccountChange::Session, cx);
        } else {
            host.changed(AccountChange::Left, cx);
        }
        cx.notify();
    }

    /// Checks the session with the server as often as [`Checks`] says, for as long as the host lives.
    pub(crate) fn keep_checked<H: Host<Self>>(cx: &mut Context<H>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(CHECK_TICK).await;
                let current = match this.update(cx, |host, _| {
                    let (account, needs) = host.split();
                    let due = account.checks.due(Instant::now(), needs.away, needs.waiting);
                    let session = account.session.clone().filter(|_| due);
                    session.map(|s| (needs.data.to_path_buf(), s))
                }) {
                    Ok(c) => c,
                    Err(_) => break,
                };
                let Some((dir, session)) = current else {
                    continue;
                };
                let was_allowed = session.allowed;
                let token = session.token.clone();
                let refreshed = cx
                    .background_executor()
                    .spawn(async move { sign_in::refresh_checked(&dir, &session) })
                    .await;
                if this
                    .update(cx, |host, cx| {
                        if host.split().0.session.as_ref().is_some_and(|s| s.token == token) {
                            Self::apply_check(host, refreshed, was_allowed, cx);
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
    }

    /// Sets the picture of an email account to a picture file's bytes, or removes it with `None`.
    pub(crate) fn set_picture<H: Host<Self>>(host: &mut H, picture: Option<Vec<u8>>, cx: &mut Context<H>) {
        let (account, needs) = host.split();
        if account.picture_busy {
            return;
        }
        let Some(session) = account.session.clone().filter(Session::is_email) else {
            return;
        };
        account.picture_busy = true;
        let dir = needs.data.to_path_buf();
        let removing = picture.is_none();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { sign_in::set_avatar(&dir, &session, picture.as_deref()) })
                .await;
            this.update(cx, |host, cx| {
                let account = host.split().0;
                account.picture_busy = false;
                match result {
                    Ok(fresh) if account.session.as_ref().is_some_and(|s| s.token == fresh.token) => {
                        account.session = Some(fresh);
                        account.toasts.push(Notification::success(if removing {
                            tr("Removed your profile picture")
                        } else {
                            tr("Changed your profile picture")
                        }));
                        Self::sync_avatar(host, cx);
                    }
                    Ok(_) => {}
                    Err(e) => account.toasts.push(Notification::error(trf!(
                        "Couldn't change your profile picture: {e}",
                        e = e
                    ))),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn sync_avatar<H: Host<Self>>(host: &mut H, cx: &mut Context<H>) {
        let (account, needs) = host.split();
        let Some(session) = account.session.as_ref() else {
            return;
        };
        let Some(link) = session.avatar.clone() else {
            if account.avatar.is_some() || account.avatar_link.is_some() {
                account.avatar = None;
                account.avatar_link = None;
                crate::services::avatar::forget(needs.data);
                cx.notify();
            }
            return;
        };
        if account.avatar_link.as_ref() == Some(&link) {
            return;
        }
        account.avatar_link = Some(link.clone());
        let dir = needs.data.to_path_buf();
        let requested = link.clone();
        cx.spawn(async move |this, cx| {
            let image = cx
                .background_executor()
                .spawn(async move { crate::services::avatar::download(&link).map(|bytes| (dir, bytes)) })
                .await;
            this.update(cx, |host, cx| {
                let account = host.split().0;
                if account.session.as_ref().and_then(|s| s.avatar.as_ref()) == Some(&requested)
                    && account.avatar_link.as_ref() == Some(&requested)
                {
                    match image {
                        Some((dir, bytes)) => {
                            crate::services::avatar::cache(&dir, &bytes);
                            account.avatar = Some(Arc::new(Image::from_bytes(ImageFormat::Png, bytes)));
                        }
                        None => account.avatar_link = None,
                    }
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }
}

impl Shell {
    /// Whether another window has the focus or a game runs: what the launcher asks its server by itself can wait then.
    pub(crate) fn away(&self) -> bool {
        !self.social.focused || self.game_busy()
    }
}

impl Host<Account> for Shell {
    fn split(&mut self) -> (&mut Account, AccountNeeds<'_>) {
        let (game_busy, away) = (self.game_busy(), self.away());
        let waiting = !away && self.access_page_open();
        (
            &mut self.account,
            AccountNeeds {
                data: &self.store.root,
                game_busy,
                away,
                waiting,
            },
        )
    }

    fn changed(&mut self, change: AccountChange, cx: &mut Context<Self>) {
        self.overlays.login_sheet = false;
        crate::features::store::StorePage::sync(self, cx);
        if matches!(change, AccountChange::Left) {
            self.room_leave(cx);
        }
        let token = self.account.session.as_ref().map(|s| s.token.as_str());
        self.rooms.follow_account(token);
        let rooms = self
            .account
            .session
            .as_ref()
            .filter(|s| s.coop)
            .map(|s| s.token.as_str());
        if let Some(parked) = self.games.parked.as_mut() {
            parked.follow_rooms(rooms);
        }
        if self.browser.follow_rooms(rooms) {
            crate::features::browser::Browser::fetch_catalog(self, cx);
        }
        self.follow_online_access(cx);
        self.social_follow_account(cx);
    }
}

/// Opens the Log in sheet, from anywhere that offers to log in.
pub(crate) fn open_login_sheet(shell: &mut Shell, _window: &mut Window, cx: &mut Context<Shell>) {
    shell.open_login_sheet(cx);
}

pub(crate) fn account_guard(game_busy: bool) -> Result<(), &'static str> {
    match game_busy {
        true => Err(swofty_i18n::tr("Close the game to sign in or out")),
        false => Ok(()),
    }
}

#[cfg(test)]
mod account_tests {
    use super::{Account, account_guard};

    #[test]
    fn the_account_is_locked_only_while_the_game_runs() {
        assert!(account_guard(false).is_ok());
        assert_eq!(account_guard(true), Err("Close the game to sign in or out"));
    }

    #[test]
    fn signing_in_or_out_is_refused_with_a_toast_while_the_game_runs() {
        let mut account = Account::default();
        assert!(!account.locked_while(false));
        assert!(account.toasts.is_empty());
        assert!(account.locked_while(true));
        assert_eq!(account.toasts.len(), 1);
    }

    #[test]
    fn co_op_access_is_what_the_server_said_and_never_adds_a_multiplayer_page() {
        use crate::shell::Page;
        use crate::shell::tabs::online_pages;
        let signed_in = |said: serde_json::Value| {
            let mut session = serde_json::json!({"token": "t", "name": "Ana"});
            session
                .as_object_mut()
                .unwrap()
                .extend(said.as_object().unwrap().clone());
            Account {
                session: Some(serde_json::from_value(session).unwrap()),
                ..Account::default()
            }
        };
        let pages = |account: &Account| online_pages(account.allowed(), false);

        let out = Account::default();
        assert!(!out.coop(), "signed out");
        assert!(pages(&out).is_empty());

        let unsaid = signed_in(serde_json::json!({"allowed": true}));
        assert!(
            !unsaid.coop(),
            "a sign-in the server said nothing about co-op for"
        );
        assert!(pages(&unsaid) == vec![Page::Multiplayer]);
        let refused = signed_in(serde_json::json!({"allowed": true, "coop": false}));
        assert!(!refused.coop());

        let cleared = signed_in(serde_json::json!({"allowed": true, "coop": true}));
        assert!(cleared.coop());
        assert!(pages(&cleared) == vec![Page::Multiplayer]);
        let alone = signed_in(serde_json::json!({"allowed": false, "coop": true}));
        assert!(alone.coop());
        assert!(pages(&alone).is_empty());
    }

    #[test]
    fn a_gone_session_signs_the_account_out() {
        let data = std::env::temp_dir().join(format!("swofty-expired-{}", std::process::id()));
        let mut account = Account {
            session: Some(serde_json::from_str(r#"{"token":"t","name":"Ana","allowed":true}"#).unwrap()),
            avatar_link: Some("old".into()),
            ..Account::default()
        };
        assert!(!account.take_refresh(None, true, &data));
        assert!(account.avatar_link.is_none());
        assert!(account.session.is_none());
        assert!(account.toasts.is_empty());
    }
}
