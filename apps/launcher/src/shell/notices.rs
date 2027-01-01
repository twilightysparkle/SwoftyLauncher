use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::{App, BorrowAppContext, Global, SharedString, Window};

pub(crate) const CAP: usize = 50;
pub(crate) const POPUP_FOR: Duration = Duration::from_secs(6);
pub(crate) const POPUPS_SHOWN: usize = 3;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    Info,
    Success,
    Warning,
    Error,
}

type Action = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(Clone)]
pub(crate) struct Notification {
    pub kind: Kind,
    pub title: Option<SharedString>,
    pub message: SharedString,
    pub sticky: bool,
    pub action: Option<(SharedString, Action)>,
}

impl Notification {
    fn of(kind: Kind, message: impl Into<SharedString>) -> Self {
        Self {
            kind,
            title: None,
            message: message.into(),
            sticky: kind == Kind::Error,
            action: None,
        }
    }

    pub(crate) fn info(message: impl Into<SharedString>) -> Self {
        Self::of(Kind::Info, message)
    }

    pub(crate) fn success(message: impl Into<SharedString>) -> Self {
        Self::of(Kind::Success, message)
    }

    pub(crate) fn warning(message: impl Into<SharedString>) -> Self {
        Self::of(Kind::Warning, message)
    }

    pub(crate) fn error(message: impl Into<SharedString>) -> Self {
        Self::of(Kind::Error, message)
    }

    pub(crate) fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub(crate) fn autohide(mut self, autohide: bool) -> Self {
        self.sticky = !autohide;
        self
    }

    pub(crate) fn action(
        mut self,
        label: impl Into<SharedString>,
        run: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.action = Some((label.into(), Rc::new(run)));
        self
    }
}

/// What a toast is about, which sets how long it stays up.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ToastKind {
    Message,
    FriendRequest,
    RoomInvite,
    GameInvite,
    FriendAccepted,
    Comment,
    Publishing,
    FriendOnline,
}

impl ToastKind {
    pub(crate) fn timeout(self) -> Duration {
        Duration::from_secs(match self {
            Self::Message | Self::FriendAccepted | Self::Comment => 6,
            Self::FriendRequest => 10,
            Self::RoomInvite | Self::GameInvite | Self::Publishing => 20,
            Self::FriendOnline => 4,
        })
    }

    /// The small mark on the sender's picture.
    pub(crate) fn icon(self) -> gpui_kit::assets::IconName {
        use gpui_kit::assets::IconName;
        match self {
            Self::Message => IconName::MessageCircle,
            Self::FriendRequest | Self::FriendAccepted => IconName::UserPlus,
            Self::RoomInvite => IconName::Flag,
            Self::GameInvite => IconName::Gamepad2,
            Self::Comment => IconName::MessageSquareText,
            Self::Publishing => IconName::Handshake,
            Self::FriendOnline => IconName::Users,
        }
    }
}

/// A rich popup from someone: their picture, a title, two lines of body, buttons, and a line counting down to
/// when it goes.
#[derive(Clone)]
pub(crate) struct Toast {
    /// The picture's link; the title's first letter stands in without one.
    pub avatar: Option<String>,
    pub title: SharedString,
    pub body: SharedString,
    pub actions: Vec<(SharedString, Action)>,
    pub timeout: Duration,
    pub kind: ToastKind,
}

impl Toast {
    pub(crate) fn new(
        kind: ToastKind,
        title: impl Into<SharedString>,
        body: impl Into<SharedString>,
    ) -> Self {
        Self {
            avatar: None,
            title: title.into(),
            body: body.into(),
            actions: Vec::new(),
            timeout: kind.timeout(),
            kind,
        }
    }

    pub(crate) fn action(
        mut self,
        label: impl Into<SharedString>,
        run: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.actions.push((label.into(), Rc::new(run)));
        self
    }
}

#[derive(Clone)]
pub(crate) struct ToastEntry {
    pub id: u64,
    pub toast: Toast,
    pub at: Instant,
}

impl ToastEntry {
    /// When the toast goes.
    pub(crate) fn ends(&self) -> Instant {
        self.at + self.toast.timeout
    }
}

#[derive(Clone)]
pub(crate) struct Entry {
    pub id: u64,
    pub note: Notification,
    pub at: Instant,
    pub read: bool,
    pub popped: bool,
}

#[derive(Default)]
pub(crate) struct Notices {
    entries: Vec<Entry>,
    next: u64,
    toasts: Vec<ToastEntry>,
}

impl Global for Notices {}

impl Notices {
    pub(crate) fn add(&mut self, note: Notification, at: Instant) -> u64 {
        if let Some(last) = self.entries.first()
            && !last.read
            && !last.popped
            && note.action.is_none()
            && last.note.action.is_none()
            && note.kind == last.note.kind
            && note.title == last.note.title
            && note.message == last.note.message
            && note.sticky == last.note.sticky
            && at.saturating_duration_since(last.at) < POPUP_FOR
        {
            return last.id;
        }
        let id = self.next;
        self.next += 1;
        self.entries.insert(
            0,
            Entry {
                id,
                note,
                at,
                read: false,
                popped: false,
            },
        );
        self.entries.truncate(CAP);
        id
    }

    pub(crate) fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub(crate) fn unread(&self) -> usize {
        self.entries.iter().filter(|e| !e.read).count()
    }

    pub(crate) fn mark_read(&mut self) {
        for e in &mut self.entries {
            e.read = true;
        }
    }

    pub(crate) fn clear(&mut self) {
        self.entries.clear();
    }

    pub(crate) fn dismiss_popup(&mut self, id: u64) {
        for e in self.entries.iter_mut().filter(|e| e.id == id) {
            e.popped = true;
        }
    }

    pub(crate) fn dismiss_popups(&mut self) {
        for e in &mut self.entries {
            e.popped = true;
        }
        self.toasts.clear();
    }

    pub(crate) fn add_toast(&mut self, toast: Toast, at: Instant) -> u64 {
        let id = self.next;
        self.next += 1;
        self.toasts.retain(|t| t.ends() > at);
        self.toasts.insert(0, ToastEntry { id, toast, at });
        self.toasts.truncate(CAP);
        id
    }

    /// The toasts still up at `now`, newest first, at most [`POPUPS_SHOWN`].
    pub(crate) fn toasts(&self, now: Instant) -> Vec<&ToastEntry> {
        self.toasts
            .iter()
            .filter(|t| t.ends() > now)
            .take(POPUPS_SHOWN)
            .collect()
    }

    pub(crate) fn dismiss_toast(&mut self, id: u64) {
        self.toasts.retain(|t| t.id != id);
    }

    /// Whether a notice or a toast is over the page at `now`.
    pub(crate) fn any_up(&self, now: Instant) -> bool {
        !self.popups(now).is_empty() || !self.toasts(now).is_empty()
    }

    pub(crate) fn popups(&self, now: Instant) -> Vec<&Entry> {
        self.entries
            .iter()
            .filter(|e| !e.popped && !e.read)
            .filter(|e| e.note.sticky || now.duration_since(e.at) < POPUP_FOR)
            .take(POPUPS_SHOWN)
            .collect()
    }
}

pub(crate) trait Notify {
    fn notify(&mut self, note: impl Into<Notification>, cx: &mut App);
}

impl Notify for Window {
    fn notify(&mut self, note: impl Into<Notification>, cx: &mut App) {
        post(note, cx);
    }
}

/// Adds a notice from work that has no window at hand, such as a state's `changed` on the shell.
pub(crate) fn post(note: impl Into<Notification>, cx: &mut App) {
    let note = note.into();
    cx.update_global(|n: &mut Notices, _| {
        n.add(note, Instant::now());
    });
    cx.refresh_windows();
}

/// Puts up a toast over the page, from anywhere.
pub(crate) fn post_toast(toast: Toast, cx: &mut App) {
    cx.update_global(|n: &mut Notices, _| {
        n.add_toast(toast, Instant::now());
    });
    cx.refresh_windows();
}

impl From<String> for Notification {
    fn from(s: String) -> Self {
        Self::info(s)
    }
}

impl From<&str> for Notification {
    fn from(s: &str) -> Self {
        Self::info(s.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(text: &str) -> Notification {
        Notification::info(text.to_owned())
    }

    #[test]
    fn newest_first_and_unread_counted() {
        let mut n = Notices::default();
        let t = Instant::now();
        n.add(note("a"), t);
        n.add(note("b"), t);
        assert_eq!(n.entries()[0].note.message.as_ref(), "b");
        assert_eq!(n.unread(), 2);
        n.mark_read();
        assert_eq!(n.unread(), 0);
        n.add(note("c"), t);
        assert_eq!(n.unread(), 1);
    }

    #[test]
    fn repeated_passive_notices_do_not_inflate_the_badge() {
        let mut n = Notices::default();
        let at = Instant::now();
        let first = n.add(note("Download complete"), at);
        assert_eq!(
            n.add(note("Download complete"), at + Duration::from_secs(1)),
            first
        );
        assert_eq!(n.unread(), 1);
        assert_ne!(n.add(note("Download complete"), at + POPUP_FOR), first);
        n.mark_read();
        n.add(note("Download complete"), at + POPUP_FOR);
        assert_eq!(n.entries().len(), 3);
        assert_eq!(n.unread(), 1);
    }

    #[test]
    fn the_list_is_capped() {
        let mut n = Notices::default();
        let t = Instant::now();
        for i in 0..CAP + 10 {
            n.add(note(&i.to_string()), t);
        }
        assert_eq!(n.entries().len(), CAP);
        assert_eq!(n.entries()[0].note.message.as_ref(), (CAP + 9).to_string());
    }

    #[test]
    fn clear_empties_the_list() {
        let mut n = Notices::default();
        n.add(note("a"), Instant::now());
        n.clear();
        assert!(n.entries().is_empty());
        assert_eq!(n.unread(), 0);
    }

    #[test]
    fn toasts_stay_up_for_their_kind_three_at_most_newest_first() {
        let mut n = Notices::default();
        let t = Instant::now();
        let dm = n.add_toast(Toast::new(ToastKind::Message, "Jordi", "see you on track"), t);
        n.add_toast(Toast::new(ToastKind::RoomInvite, "Ashton", "invited you"), t);
        n.add_toast(
            Toast::new(ToastKind::FriendRequest, "Mia", "wants to be friends"),
            t,
        );
        n.add_toast(Toast::new(ToastKind::FriendOnline, "Leo", "is online"), t);
        let up: Vec<&str> = n.toasts(t).iter().map(|e| e.toast.title.as_ref()).collect();
        assert_eq!(up, ["Leo", "Mia", "Ashton"]);
        let later: Vec<&str> = n
            .toasts(t + Duration::from_secs(7))
            .iter()
            .map(|e| e.toast.title.as_ref())
            .collect();
        assert_eq!(
            later,
            ["Mia", "Ashton"],
            "the message and the online popup are gone after 6 and 4 s"
        );
        assert_eq!(n.toasts(t + Duration::from_secs(11)).len(), 1);
        assert!(n.toasts(t + Duration::from_secs(20)).is_empty());
        n.dismiss_toast(dm);
        assert!(n.toasts.iter().all(|e| e.id != dm));
    }

    #[test]
    fn opening_the_panel_clears_the_toasts_and_ids_never_repeat() {
        let mut n = Notices::default();
        let t = Instant::now();
        let a = n.add(note("a"), t);
        let b = n.add_toast(Toast::new(ToastKind::Comment, "Kenji", "replied"), t);
        assert_ne!(a, b);
        n.dismiss_popups();
        assert!(n.toasts(t).is_empty());
    }

    #[test]
    fn something_is_up_until_the_last_notice_and_toast_are_gone() {
        let mut n = Notices::default();
        let t = Instant::now();
        assert!(!n.any_up(t));
        n.add(note("quick"), t);
        assert!(n.any_up(t));
        assert!(!n.any_up(t + POPUP_FOR));
        n.add_toast(Toast::new(ToastKind::FriendOnline, "Leo", "is online"), t);
        assert!(n.any_up(t + Duration::from_secs(3)));
        assert!(!n.any_up(t + POPUP_FOR));
        let failed = n.add(Notification::error("Could not install".to_owned()), t);
        let later = t + POPUP_FOR * 100;
        assert!(n.any_up(later), "a failure stays until it is dismissed");
        n.dismiss_popup(failed);
        assert!(!n.any_up(later));
    }

    #[test]
    fn popups_expire_unless_sticky_and_stop_once_read() {
        let mut n = Notices::default();
        let t = Instant::now();
        n.add(note("quick"), t);
        n.add(Notification::error("bad".to_owned()), t);
        assert_eq!(n.popups(t).len(), 2);
        let later = t + POPUP_FOR + Duration::from_secs(1);
        let left = n.popups(later);
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].note.message.as_ref(), "bad");
        n.mark_read();
        assert!(n.popups(t).is_empty());
    }
}
