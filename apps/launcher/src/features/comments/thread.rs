//! An addon's comment thread as the Comments tab holds it, and the changes the player's actions make to it.

use std::collections::HashMap;
use std::ops::Range;

use swofty_core::catalog::Publisher;
use swofty_core::social::{Comment, Comments};

/// How many replies a comment shows before "Show more replies".
pub(crate) const FIRST_REPLIES: usize = 3;
/// How many characters a comment has before the composer counts them.
pub(crate) const COUNT_FROM: usize = 1800;

/// The comments loaded so far: the pinned one, the top-level ones in order, and the replies "Show more replies"
/// loaded past each comment's first three.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Thread {
    pub(crate) pinned: Option<Comment>,
    pub(crate) items: Vec<Comment>,
    pub(crate) next: Option<String>,
    pub(crate) count: u32,
    pub(crate) more: HashMap<String, Replies>,
    /// How many pages of top-level comments are loaded.
    pub(crate) pages: u32,
}

/// The replies to one comment loaded past its first three, and the cursor for the rest.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Replies {
    pub(crate) comments: Vec<Comment>,
    pub(crate) next: Option<String>,
}

impl Thread {
    pub(crate) fn from_page(page: Comments) -> Self {
        Self {
            pinned: page.pinned,
            items: page.comments,
            next: page.next,
            count: page.count,
            more: HashMap::new(),
            pages: 1,
        }
    }

    /// Takes a fresh first page in place of the one shown. The pages "Show more" loaded past it stay, and so do
    /// the replies loaded past a comment's first ones, with a cursor to the replies posted since.
    pub(crate) fn refresh(&mut self, page: Comments) {
        let mut fresh = Self::from_page(page);
        if self.pages > 1 {
            let older: Vec<Comment> = std::mem::take(&mut self.items)
                .into_iter()
                .filter(|c| !fresh.items.iter().any(|f| f.id == c.id))
                .collect();
            fresh.items.extend(older);
            fresh.next = self.next.take();
            fresh.pages = self.pages;
        }
        let more: HashMap<String, Replies> = std::mem::take(&mut self.more)
            .into_iter()
            .filter(|(parent, _)| fresh.find(parent).is_some())
            .collect();
        fresh.more = more;
        let cursors: Vec<(String, String)> = fresh
            .more
            .iter()
            .filter(|(_, r)| r.next.is_none())
            .filter_map(|(id, _)| {
                let parent = fresh.find(id)?;
                if fresh.hidden_replies(parent) == 0 {
                    return None;
                }
                Some((id.clone(), fresh.replies_of(parent).last()?.id.clone()))
            })
            .collect();
        for (id, cursor) in cursors {
            if let Some(r) = fresh.more.get_mut(&id) {
                r.next = Some(cursor);
            }
        }
        *self = fresh;
    }

    /// Adds the next page of top-level comments, leaving out any already shown.
    pub(crate) fn append(&mut self, page: Comments) {
        for c in page.comments {
            if !self.items.iter().any(|o| o.id == c.id) {
                self.items.push(c);
            }
        }
        self.next = page.next;
        self.count = page.count.max(self.count);
        self.pages += 1;
    }

    /// The top-level comments in the order they show: the pinned one first.
    pub(crate) fn top(&self) -> Vec<&Comment> {
        let pinned = self.pinned.as_ref().map(|c| c.id.as_str());
        self.pinned
            .iter()
            .chain(self.items.iter().filter(|c| Some(c.id.as_str()) != pinned))
            .collect()
    }

    /// The replies to `parent` that show: its first ones, then those loaded past them.
    pub(crate) fn replies_of<'a>(&'a self, parent: &'a Comment) -> Vec<&'a Comment> {
        let mut shown: Vec<&Comment> = parent.first_replies.iter().collect();
        if let Some(more) = self.more.get(&parent.id) {
            for c in &more.comments {
                if !shown.iter().any(|o| o.id == c.id) {
                    shown.push(c);
                }
            }
        }
        shown
    }

    /// How many replies to `parent` aren't shown yet.
    pub(crate) fn hidden_replies(&self, parent: &Comment) -> u32 {
        parent
            .replies
            .saturating_sub(self.replies_of(parent).len() as u32)
    }

    /// The cursor to load more replies to `parent` from: after the last one shown.
    pub(crate) fn replies_cursor(&self, parent: &Comment) -> Option<String> {
        match self.more.get(&parent.id) {
            Some(more) => more.next.clone(),
            None => parent.first_replies.last().map(|c| c.id.clone()),
        }
    }

    /// Adds a page of replies to `parent`.
    pub(crate) fn add_replies(&mut self, parent: &str, page: Comments) {
        let more = self.more.entry(parent.to_owned()).or_default();
        for c in page.comments {
            if !more.comments.iter().any(|o| o.id == c.id) {
                more.comments.push(c);
            }
        }
        more.next = page.next;
    }

    /// Runs `change` on every copy of the comment `id`: the pinned one is also in the list. True when found.
    pub(crate) fn update(&mut self, id: &str, change: impl Fn(&mut Comment)) -> bool {
        let mut found = false;
        let mut visit = |c: &mut Comment| {
            if c.id == id {
                change(c);
                found = true;
            }
        };
        for c in self.pinned.iter_mut().chain(self.items.iter_mut()) {
            visit(c);
            for r in &mut c.first_replies {
                visit(r);
            }
        }
        for r in self.more.values_mut().flat_map(|r| r.comments.iter_mut()) {
            visit(r);
        }
        found
    }

    pub(crate) fn find(&self, id: &str) -> Option<&Comment> {
        self.pinned
            .iter()
            .chain(&self.items)
            .flat_map(|c| std::iter::once(c).chain(&c.first_replies))
            .chain(self.more.values().flat_map(|r| &r.comments))
            .find(|c| c.id == id)
    }

    /// Likes or unlikes `id` before the server answers. Returns what it was, to put back if the server refuses.
    pub(crate) fn like(&mut self, id: &str, on: bool) -> Option<(u32, bool)> {
        let was = self.find(id).map(|c| (c.likes, c.liked))?;
        if was.1 != on {
            self.update(id, |c| {
                c.liked = on;
                c.likes = if on {
                    c.likes + 1
                } else {
                    c.likes.saturating_sub(1)
                };
            });
        }
        Some(was)
    }

    pub(crate) fn set_likes(&mut self, id: &str, likes: u32, liked: bool) {
        self.update(id, |c| {
            c.likes = likes;
            c.liked = liked;
        });
    }

    /// Takes the player's new comment: a top-level one goes first, a reply after the parent's others.
    pub(crate) fn posted(&mut self, c: Comment) {
        self.count += 1;
        let Some(parent) = c.parent.clone() else {
            self.items.insert(0, c);
            return;
        };
        let first = self
            .find(&parent)
            .is_some_and(|p| p.first_replies.len() < FIRST_REPLIES && self.hidden_replies(p) == 0);
        let reply = c.clone();
        self.update(&parent, |p| {
            p.replies += 1;
            if first {
                p.first_replies.push(reply.clone());
            }
        });
        if !first {
            let next = self.find(&parent).and_then(|p| self.replies_cursor(p));
            self.more
                .entry(parent)
                .or_insert_with(|| Replies {
                    comments: Vec::new(),
                    next,
                })
                .comments
                .push(c);
        }
    }

    /// Takes the server's copy of an edited comment.
    pub(crate) fn edited(&mut self, c: &Comment) {
        self.update(&c.id, |o| {
            o.body.clone_from(&c.body);
            o.edited_at = c.edited_at;
        });
    }

    /// Takes a deleted comment out. A top-level one with replies stays as "Comment removed".
    pub(crate) fn removed(&mut self, id: &str) {
        let Some(gone) = self.find(id).cloned() else {
            return;
        };
        self.count = self.count.saturating_sub(1);
        if let Some(parent) = &gone.parent {
            self.update(parent, |p| {
                p.replies = p.replies.saturating_sub(1);
                p.first_replies.retain(|r| r.id != id);
            });
            if let Some(more) = self.more.get_mut(parent) {
                more.comments.retain(|r| r.id != id);
            }
            return;
        }
        if gone.replies > 0 {
            self.update(id, |c| {
                c.deleted = true;
                c.body.clear();
                c.pinned = false;
            });
        } else {
            self.items.retain(|c| c.id != id);
        }
        if self.pinned.as_ref().is_some_and(|p| p.id == id) {
            self.pinned = None;
        }
    }

    /// Pins `id`, unpinning the one pinned before, or unpins it.
    pub(crate) fn pin(&mut self, id: &str, on: bool) {
        let before = self.pinned.take().map(|p| p.id);
        if let Some(before) = before.filter(|b| b != id) {
            self.update(&before, |c| c.pinned = false);
        }
        self.update(id, |c| c.pinned = on);
        if on {
            self.pinned = self.find(id).cloned();
        }
    }
}

/// What the `⋯` menu of a comment offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    Edit,
    Pin,
    Unpin,
    Delete,
    Report,
}

/// The menu of `c` for the player `me` (None signed out), who moderates the thread when `moderator`.
pub(crate) fn acts(c: &Comment, me: Option<&str>, moderator: bool) -> Vec<Act> {
    let Some(me) = me else {
        return Vec::new();
    };
    if c.deleted {
        return Vec::new();
    }
    let own = c.author.id == me;
    let mut acts = Vec::new();
    if own {
        acts.push(Act::Edit);
    }
    if moderator && c.parent.is_none() {
        acts.push(if c.pinned { Act::Unpin } else { Act::Pin });
    }
    if own || moderator {
        acts.push(Act::Delete);
    } else {
        acts.push(Act::Report);
    }
    acts
}

/// Whether `me` moderates an addon's comments: one of its `publishers`, or staff.
pub(crate) fn moderates(me: Option<&str>, publishers: &[Publisher], staff: bool) -> bool {
    me.is_some() && (staff || publishers.iter().any(|p| Some(p.id.as_str()) == me))
}

/// The composer's count, "1834 / 2000", once the text passes [`COUNT_FROM`] characters.
pub(crate) fn counter(text: &str, max: usize) -> Option<String> {
    let n = text.chars().count();
    (n > COUNT_FROM).then(|| format!("{n} / {max}"))
}

/// Whether `text` can be posted: something besides spaces, within `max` characters.
pub(crate) fn postable(text: &str, max: usize) -> bool {
    !text.trim().is_empty() && text.chars().count() <= max
}

/// The byte ranges of the web links in `text`.
pub(crate) fn links(text: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut at = 0;
    for word in text.split_inclusive(char::is_whitespace) {
        let bare = word.trim_end();
        if bare.starts_with("https://") || bare.starts_with("http://") {
            let link = bare.trim_end_matches(['.', ',', ')', '!', '?', ';', ':']);
            if link.len() > "https://".len() {
                found.push(at..at + link.len());
            }
        }
        at += word.len();
    }
    found
}
