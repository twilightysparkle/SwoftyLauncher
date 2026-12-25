//! What the Comments tab asks of the server, and what it does with the answers. Mocked comments change in place.

use std::collections::BTreeSet;
use std::time::Instant;

use gpui_kit::component::WindowExt;
use gpui_kit::component::input::TextareaState;
use gpui_kit::*;
use swofty_core::online::server::api::ApiError;
use swofty_core::social::client::SocialError;
use swofty_core::social::comments::{self, MAX_BODY, Sort};
use swofty_core::social::{Comment, Notification, NotificationKind, clock};
use swofty_i18n::{tr, trf};

use super::thread::{Thread, postable};
use super::{Comments, Load, mock, mocked, stale};
use crate::shell::Shell;
use crate::ui::Answers;

/// What the player is told when an action fails: the server's sentence, or that it couldn't be reached.
fn failure(e: &ApiError) -> String {
    if e.status == 0 {
        tr("Couldn't reach the server. Try again in a moment.").to_owned()
    } else {
        e.message.clone()
    }
}

impl Comments {
    /// Starts over on `addon`'s thread, keeping the comment a notification asked to show.
    fn begin(&mut self, addon: &str) -> u64 {
        self.addon = Some(addon.to_owned());
        self.load = Load::Loading;
        self.thread = Thread::default();
        self.more_loading = false;
        self.replies_loading.clear();
        self.replying = None;
        self.editing = None;
        self.error = None;
        self.generation += 1;
        self.generation
    }

    /// Leaves the thread's marked comment behind, as opening another addon's page does.
    /// Shows why sending the text in the box `input` failed, keeping the text there: under the box when the
    /// screening refused it or a speaking ban met it with no end said, the boxes shut while a ban with an end
    /// lasts, else above the thread.
    fn refuse(&mut self, input: EntityId, e: SocialError) {
        match e {
            SocialError::Blocked(message) => self.refused = Some((input, message)),
            SocialError::Muted(m) if m.lasts(swofty_core::time::now_secs()) => self.muted = Some(m),
            SocialError::Muted(m) => self.refused = Some((input, m.message)),
            SocialError::Api(e) => self.error = Some(failure(&e)),
            e => self.error = Some(e.to_string()),
        }
    }

    /// What the shut boxes say while a speaking ban lasts.
    pub(super) fn muted_line(&self) -> Option<String> {
        let now = swofty_core::time::now_secs();
        let m = self.muted.as_ref().filter(|m| m.lasts(now))?;
        let ends = crate::features::social::format::ends(m.until, now, clock::offset(now))?;
        Some(trf!(
            "You're muted {ends}, so you can't post comments.",
            ends = ends
        ))
    }

    pub(crate) fn leave(&mut self) {
        self.highlight = None;
        self.scroll_to = false;
        self.jump = false;
        self.visit = None;
    }

    /// Notes that the page draws the thread in the page visit `visit`. True when it wasn't drawn in it yet.
    fn opened(&mut self, visit: usize) -> bool {
        self.visit.replace(visit) != Some(visit)
    }

    /// Whether the thread on show wants loading again at `now`: it is old, or the server didn't give it.
    fn stale(&self, now: Instant) -> bool {
        match self.load {
            Load::Ready => stale(self.loaded_at, now),
            Load::Unavailable => true,
            Load::Idle | Load::Loading => false,
        }
    }

    /// Whether the thread on show is `addon`'s.
    pub(crate) fn shows(&self, addon: &str) -> bool {
        self.addon.as_deref() == Some(addon)
    }
}

/// Empties `input` once the current update is over, since setting its text needs the window.
fn clear(input: &Entity<TextareaState>, window: AnyWindowHandle, cx: &mut App) {
    let input = input.clone();
    cx.defer(move |cx| {
        window
            .update(cx, |_, window, cx| {
                input.update(cx, |s, cx| s.set_value("", window, cx))
            })
            .ok();
    });
}

impl Shell {
    /// The signed-in player's id, or a made-up one when the comments are mocked for a fake sign-in.
    pub(super) fn comment_me(&self) -> Option<String> {
        match &self.account.session {
            Some(s) => s.id.clone(),
            None => (mocked() && self.account.display_name().is_some()).then(|| mock::ME.to_owned()),
        }
    }

    /// Whether the player can write comments: signed in, or fake signed in while mocked.
    pub(super) fn comment_signed_in(&self) -> bool {
        self.account.session.is_some() || (mocked() && self.account.display_name().is_some())
    }

    fn comment_token(&self) -> Option<String> {
        self.account.session.as_ref().map(|s| s.token.clone())
    }

    pub(super) fn run_comments<T: Send + 'static, E: Send + 'static>(
        &mut self,
        work: impl FnOnce() -> Result<T, E> + Send + 'static,
        done: impl FnOnce(&mut Shell, Result<T, E>, &mut Context<Shell>) + 'static,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let answer = cx.background_executor().spawn(async move { work() }).await;
            this.update(cx, |s, cx| {
                done(s, answer, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Loads `addon`'s thread as its page draws it: the first time, and again when the page opens on a stale one.
    pub(crate) fn show_comments(&mut self, addon: &str, cx: &mut Context<Self>) {
        let visit = self.navigation.transition;
        let c = &mut self.browser.comments;
        let opened = c.opened(visit);
        if !c.shows(addon) {
            self.load_comments(addon, cx);
        } else if opened && c.stale(Instant::now()) {
            self.refresh_comments(cx);
        }
    }

    /// Loads the first page of `addon`'s thread in the sort chosen.
    pub(super) fn load_comments(&mut self, addon: &str, cx: &mut Context<Self>) {
        let ticket = self.browser.comments.begin(addon);
        if mocked() {
            let c = &mut self.browser.comments;
            c.thread = mock::thread(addon, c.sort);
            c.load = Load::Ready;
            c.loaded_at = Some(Instant::now());
            return;
        }
        let (token, sort, id) = (self.comment_token(), self.browser.comments.sort, addon.to_owned());
        self.run_comments(
            move || comments::list(token.as_deref(), &id, sort, None),
            move |s, answer, cx| {
                let c = &mut s.browser.comments;
                if c.generation != ticket {
                    return;
                }
                match answer {
                    Ok(page) => {
                        c.thread = Thread::from_page(page);
                        c.load = Load::Ready;
                        c.loaded_at = Some(Instant::now());
                        s.comment_avatars(cx);
                    }
                    Err(e) if comments::unavailable(&e) => c.load = Load::Unavailable,
                    Err(e) => {
                        c.load = Load::Unavailable;
                        c.error = Some(failure(&e));
                    }
                }
            },
            cx,
        );
    }

    /// Loads the thread on show again without leaving it, so the page keeps its place: the first page comes in
    /// fresh and what the player loaded past it stays. A thread the server didn't give loads from the start.
    pub(super) fn refresh_comments(&mut self, cx: &mut Context<Self>) {
        let c = &mut self.browser.comments;
        let Some(addon) = c.addon.clone() else {
            return;
        };
        match c.load {
            Load::Ready => {}
            Load::Unavailable => return self.load_comments(&addon, cx),
            Load::Idle | Load::Loading => return,
        }
        if mocked() {
            c.loaded_at = Some(Instant::now());
            return;
        }
        c.refreshes += 1;
        let (ticket, refresh, sort) = (c.generation, c.refreshes, c.sort);
        let token = self.comment_token();
        self.run_comments(
            move || comments::list(token.as_deref(), &addon, sort, None),
            move |s, answer, cx| {
                let c = &mut s.browser.comments;
                if c.generation != ticket || c.refreshes != refresh {
                    return;
                }
                if let Ok(page) = answer {
                    c.thread.refresh(page);
                    c.loaded_at = Some(Instant::now());
                    s.comment_avatars(cx);
                }
            },
            cx,
        );
    }

    /// Loads the thread on show again when a notification says someone commented on its addon, replied in it or
    /// pinned a comment there.
    pub(crate) fn comment_notice(&mut self, n: &Notification, cx: &mut Context<Self>) {
        let about = matches!(
            n.kind,
            NotificationKind::CommentOnAddon
                | NotificationKind::CommentReply
                | NotificationKind::CommentPinned
        );
        let addon = n.data.get("addon").and_then(serde_json::Value::as_str);
        if about && addon.is_some_and(|a| self.browser.comments.shows(a)) {
            self.refresh_comments(cx);
        }
    }

    pub(super) fn sort_comments(&mut self, sort: Sort, cx: &mut Context<Self>) {
        let c = &mut self.browser.comments;
        if c.sort == sort {
            return;
        }
        c.sort = sort;
        if let Some(addon) = c.addon.clone() {
            self.load_comments(&addon, cx);
        }
        cx.notify();
    }

    /// Loads the next page of top-level comments.
    pub(super) fn more_comments(&mut self, cx: &mut Context<Self>) {
        let c = &mut self.browser.comments;
        let (Some(addon), Some(cursor)) = (c.addon.clone(), c.thread.next.clone()) else {
            return;
        };
        if c.more_loading {
            return;
        }
        if mocked() {
            c.thread.append(mock::older(&addon));
            return;
        }
        c.more_loading = true;
        let (ticket, sort, token) = (c.generation, c.sort, self.comment_token());
        self.run_comments(
            move || comments::list(token.as_deref(), &addon, sort, Some(&cursor)),
            move |s, answer, cx| {
                let c = &mut s.browser.comments;
                if c.generation != ticket {
                    return;
                }
                c.more_loading = false;
                match answer {
                    Ok(page) => {
                        c.thread.append(page);
                        s.comment_avatars(cx);
                    }
                    Err(e) => c.error = Some(failure(&e)),
                }
            },
            cx,
        );
    }

    /// Loads the replies to `parent` past the ones shown.
    pub(super) fn more_replies(&mut self, parent: &str, cx: &mut Context<Self>) {
        let c = &mut self.browser.comments;
        let Some(cursor) = c.thread.find(parent).and_then(|p| c.thread.replies_cursor(p)) else {
            return;
        };
        if !c.replies_loading.insert(parent.to_owned()) {
            return;
        }
        let ticket = c.generation;
        if mocked() {
            let page = mock::replies(parent);
            c.replies_loading.remove(parent);
            c.thread.add_replies(parent, page);
            return;
        }
        let (token, id, target) = (self.comment_token(), parent.to_owned(), parent.to_owned());
        self.run_comments(
            move || comments::replies(token.as_deref(), &id, Some(&cursor)),
            move |s, answer, cx| {
                let c = &mut s.browser.comments;
                if c.generation != ticket {
                    return;
                }
                c.replies_loading.remove(&target);
                match answer {
                    Ok(page) => {
                        c.thread.add_replies(&target, page);
                        s.comment_avatars(cx);
                    }
                    Err(e) => c.error = Some(failure(&e)),
                }
            },
            cx,
        );
    }

    /// Posts the composer's text, or the reply box's under `parent`.
    pub(super) fn send_comment(&mut self, parent: Option<String>, cx: &mut Context<Self>) {
        let c = &self.browser.comments;
        let input = if parent.is_some() {
            c.reply.clone()
        } else {
            c.composer.clone()
        };
        let body = input.read(cx).value().trim().to_owned();
        let Some(addon) = c
            .addon
            .clone()
            .filter(|_| postable(&body, MAX_BODY) && !c.sending && c.muted_line().is_none())
        else {
            return;
        };
        let window = self.browser.window;
        let box_id = input.entity_id();
        let posted = move |s: &mut Shell, comment: Comment, cx: &mut Context<Shell>| {
            let c = &mut s.browser.comments;
            c.sending = false;
            c.replying = None;
            c.error = None;
            c.thread.posted(comment);
            clear(&input, window, cx);
            s.refresh_comments(cx);
        };
        if mocked() {
            match mock::screened(&body) {
                Ok(()) => {
                    let comment = mock::posted(&addon, self.comment_me().as_deref(), &body, parent);
                    posted(self, comment, cx);
                }
                Err(e) => self.browser.comments.refuse(box_id, e),
            }
            return;
        }
        let Some(token) = self.comment_token() else {
            return;
        };
        let ticket = self.browser.comments.generation;
        self.browser.comments.sending = true;
        self.run_comments(
            move || comments::post(&token, &addon, &body, parent.as_deref()),
            move |s, answer, cx| match answer {
                Ok(comment) if s.browser.comments.generation == ticket => posted(s, comment, cx),
                Ok(_) => s.browser.comments.sending = false,
                Err(e) => {
                    s.browser.comments.sending = false;
                    s.browser.comments.refuse(box_id, e);
                }
            },
            cx,
        );
    }

    /// Opens the edit box on the player's comment `id`, filled with its text.
    pub(super) fn start_edit(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let c = &mut self.browser.comments;
        let Some(body) = c.thread.find(id).map(|c| c.body.clone()) else {
            return;
        };
        c.editing = Some(id.to_owned());
        c.refused = None;
        c.edit.update(cx, |s, cx| {
            s.set_value(body, window, cx);
            s.focus(window, cx);
        });
        cx.notify();
    }

    /// Saves the edit box's text over the comment being edited.
    pub(super) fn save_edit(&mut self, cx: &mut Context<Self>) {
        let c = &self.browser.comments;
        let body = c.edit.read(cx).value().trim().to_owned();
        let Some(id) = c
            .editing
            .clone()
            .filter(|_| postable(&body, MAX_BODY) && !c.sending && c.muted_line().is_none())
        else {
            return;
        };
        let box_id = c.edit.entity_id();
        if mocked() {
            let c = &mut self.browser.comments;
            if let Err(e) = mock::screened(&body) {
                c.refuse(box_id, e);
                return;
            }
            let edited = Comment {
                id,
                body,
                edited_at: Some(mock::now()),
                ..Comment::default()
            };
            c.thread.edited(&edited);
            c.editing = None;
            return;
        }
        let Some(token) = self.comment_token() else {
            return;
        };
        self.browser.comments.sending = true;
        self.run_comments(
            move || comments::edit(&token, &id, &body),
            move |s, answer, _| {
                let c = &mut s.browser.comments;
                c.sending = false;
                match answer {
                    Ok(comment) => {
                        c.thread.edited(&comment);
                        c.editing = None;
                    }
                    Err(e) => c.refuse(box_id, e),
                }
            },
            cx,
        );
    }

    /// Asks before deleting the comment `id`, then deletes it.
    pub(super) fn confirm_delete(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let shell = cx.entity().downgrade();
        let id = id.to_owned();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let (shell, id) = (shell.clone(), id.clone());
            alert
                .title(tr("Delete this comment?"))
                .description(tr("It's removed for everyone. Replies to it stay."))
                .footer(Answers::new(tr("Delete")))
                .on_ok(move |_, _, cx| {
                    shell.update(cx, |s, cx| s.delete_comment(&id, cx)).ok();
                    true
                })
        });
    }

    fn delete_comment(&mut self, id: &str, cx: &mut Context<Self>) {
        if mocked() {
            self.browser.comments.thread.removed(id);
            cx.notify();
            return;
        }
        let Some(token) = self.comment_token() else {
            return;
        };
        let id = id.to_owned();
        let gone = id.clone();
        self.run_comments(
            move || comments::delete(&token, &id),
            move |s, answer, _| match answer {
                Ok(()) => s.browser.comments.thread.removed(&gone),
                Err(e) => s.browser.comments.error = Some(failure(&e)),
            },
            cx,
        );
    }

    /// Likes or unlikes `id` at once, and puts it back if the server refuses.
    pub(super) fn like_comment(&mut self, id: &str, on: bool, cx: &mut Context<Self>) {
        let Some(was) = self.browser.comments.thread.like(id, on) else {
            return;
        };
        cx.notify();
        if mocked() {
            return;
        }
        let Some(token) = self.comment_token() else {
            self.browser.comments.thread.set_likes(id, was.0, was.1);
            return;
        };
        let (id, target) = (id.to_owned(), id.to_owned());
        self.run_comments(
            move || comments::like(&token, &id, on),
            move |s, answer, _| {
                let c = &mut s.browser.comments;
                match answer {
                    Ok(liked) => c.thread.set_likes(&target, liked.likes, liked.liked),
                    Err(e) => {
                        c.thread.set_likes(&target, was.0, was.1);
                        c.error = Some(failure(&e));
                    }
                }
            },
            cx,
        );
    }

    pub(super) fn pin_comment(&mut self, id: &str, on: bool, cx: &mut Context<Self>) {
        if mocked() {
            self.browser.comments.thread.pin(id, on);
            cx.notify();
            return;
        }
        let Some(token) = self.comment_token() else {
            return;
        };
        let (id, target) = (id.to_owned(), id.to_owned());
        self.run_comments(
            move || comments::pin(&token, &id, on),
            move |s, answer, _| match answer {
                Ok(()) => s.browser.comments.thread.pin(&target, on),
                Err(e) => s.browser.comments.error = Some(failure(&e)),
            },
            cx,
        );
    }

    /// Loads the pictures of the thread's authors that aren't in yet.
    fn comment_avatars(&mut self, cx: &mut Context<Self>) {
        let c = &mut self.browser.comments;
        let wanted: BTreeSet<String> = c
            .thread
            .top()
            .into_iter()
            .flat_map(|t| std::iter::once(t).chain(c.thread.replies_of(t)))
            .filter_map(|t| t.author.avatar.clone())
            .filter(|url| !self.browser.avatars.contains_key(url) && !c.avatars_asked.contains(url))
            .collect();
        if wanted.is_empty() {
            return;
        }
        c.avatars_asked.extend(wanted.iter().cloned());
        let dir = crate::features::browser::avatar_dir(&self.store.root);
        cx.spawn(async move |this, cx| {
            let faces = cx
                .background_executor()
                .spawn(async move { crate::features::browser::images(&dir, &wanted, &BTreeSet::new()) })
                .await;
            this.update(cx, |s, cx| {
                s.browser.avatars.extend(faces);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
