//! The DB Editor's Inbox: the career's mail, newest first, to read, mark read or unread, delete and restore, and the
//! News desk that writes new mail and news articles into it. Mail the game still waits on can't be deleted. Pinning
//! stays in the CLI: the game's inbox shows no pin, so a Pin button would change nothing a player can see.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::{Disableable, Selectable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::games::f1_manager_24::career::inbox::{Binned, Letter, Mail, Wait};
use swofty_core::games::f1_manager_24::career::news::{
    self, Block, Card, Category, Person, Sender, Story, StoryKind, Words,
};
use swofty_core::games::f1_manager_24::career::{Career, Change, loc, names, strings};
use swofty_i18n::{tr, trf, trn};

use super::Place;
use super::page::nav_row;
use crate::shell::Shell;
use crate::shell::notices::{Notification, post};
use crate::ui::scale::{Hit, font_px, px};
use crate::ui::theme::{Palette, SCROLLBAR_GAP, ScrollArea};
use crate::ui::{Callout, Chip, EmptyState, label, tag};

/// What the Inbox shows of the open career, read again whenever the career changes.
#[derive(Default)]
pub(crate) struct Inbox {
    pub(crate) stale: bool,
    pub(crate) mails: Vec<Mail>,
    pub(crate) bin: Vec<Binned>,
    pub(crate) people: Vec<Person>,
    pub(crate) letter: Option<Letter>,
    pub(crate) trouble: Option<String>,
}

/// The News desk's story being written, and what the Inbox page has open.
pub(crate) struct Desk {
    pub(crate) subject: Entity<InputState>,
    pub(crate) body: Entity<TextareaState>,
    pub(crate) writing: bool,
    pub(crate) kind: StoryKind,
    pub(crate) from: Sender,
    pub(crate) picture: Option<String>,
    pub(crate) card: bool,
    pub(crate) important: bool,
    pub(crate) show_bin: bool,
    pub(crate) orphans: Option<Vec<strings::Orphan>>,
    _subs: Vec<Subscription>,
}

impl Desk {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Shell>) -> Self {
        let subject = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Headline")));
        let body = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(tr("The story. A blank line starts a new paragraph."))
                .auto_grow(4, 14)
        });
        let redraw = |_: &mut Shell, _: Entity<InputState>, e: &InputEvent, cx: &mut Context<Shell>| {
            if matches!(e, InputEvent::Change) {
                cx.notify();
            }
        };
        let redraw_body =
            |_: &mut Shell, _: Entity<TextareaState>, e: &InputEvent, cx: &mut Context<Shell>| {
                if matches!(e, InputEvent::Change) {
                    cx.notify();
                }
            };
        let subs = vec![cx.subscribe(&subject, redraw), cx.subscribe(&body, redraw_body)];
        Self {
            subject,
            body,
            writing: false,
            kind: StoryKind::News,
            from: Sender::Swofty,
            picture: None,
            card: true,
            important: false,
            show_bin: false,
            orphans: None,
            _subs: subs,
        }
    }
}

/// Why a text can't be sent yet: the game's literals end at `|`, `[` and `]`.
fn unsendable(text: &str) -> bool {
    !text.is_empty() && loc::literal(text).is_none()
}

fn wait_note(m: &Mail) -> Option<&'static str> {
    match m.waits {
        Wait::Answer if !m.answered => Some(tr("Waits for an answer")),
        Wait::Reading => Some(tr("Waits to be read")),
        _ => None,
    }
}

fn mail_matches(m: &Mail, words: &[String]) -> bool {
    let hay = format!("{}\n{}\n{}\n{}", m.subject, m.from, m.date, names::shown(m.day)).to_lowercase();
    words.iter().all(|w| hay.contains(w.as_str()))
}

impl Shell {
    pub(super) fn career_nav_inbox(&self, place: &Place, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        if !news::PROVEN {
            return div().into_any_element();
        }
        v_flex()
            .gap(px(2.))
            .child(label(tr("STORIES"), p).px(px(10.)).pb(px(4.)))
            .child(
                nav_row(
                    "career-nav-inbox",
                    IconName::Inbox,
                    tr("Inbox and News desk"),
                    *place == Place::Inbox,
                    p,
                )
                .on_click(cx.listener(|this, _, window, cx| this.career_go(Place::Inbox, window, cx))),
            )
            .into_any_element()
    }

    fn inbox_read(&mut self) {
        let root = self.store.root.clone();
        let Some(open) = self.save_editor.open.as_mut() else {
            return;
        };
        let Some(career) = open.career.as_ref() else {
            return;
        };
        let inbox = &mut open.inbox;
        inbox.stale = false;
        match career.inbox(&root) {
            Ok(mails) => {
                inbox.mails = mails;
                inbox.trouble = None;
            }
            Err(e) => inbox.trouble = Some(e.to_string()),
        }
        inbox.bin = career.bin(&root);
        inbox.people = news::people(career.db()).unwrap_or_default();
        if let Some(id) = inbox.letter.as_ref().map(|l| l.mail.id) {
            inbox.letter = career.letter(id, &root).ok();
        }
    }

    /// Runs an inbox change on the open career and reads the page again; a refused change says why.
    fn inbox_change(
        &mut self,
        change: impl FnOnce(&mut Career, &std::path::Path) -> swofty_core::Result<Vec<Change>>,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.save_editor.editable() {
            return false;
        }
        let root = self.store.root.clone();
        let Some(career) = self.save_editor.open.as_mut().and_then(|o| o.career.as_mut()) else {
            return false;
        };
        let done = match change(career, &root) {
            Ok(_) => true,
            Err(e) => {
                post(Notification::warning(e.to_string()), cx);
                false
            }
        };
        self.career_reload(cx);
        done
    }

    fn inbox_open(&mut self, id: i64, cx: &mut Context<Self>) {
        let root = self.store.root.clone();
        let Some(open) = self.save_editor.open.as_mut() else {
            return;
        };
        let Some(career) = open.career.as_ref() else {
            return;
        };
        open.inbox.letter = match open.inbox.letter.as_ref().is_some_and(|l| l.mail.id == id) {
            true => None,
            false => match career.letter(id, &root) {
                Ok(l) => Some(l),
                Err(e) => {
                    post(Notification::warning(e.to_string()), cx);
                    None
                }
            },
        };
        cx.notify();
    }

    fn desk_story(&self, cx: &App) -> Story {
        let d = &self.save_editor.desk;
        let subject = d.subject.read(cx).value().trim().to_owned();
        let body = d.body.read(cx).value().trim().to_owned();
        let cards = match (d.card, &d.from) {
            (true, Sender::Staff(id)) => vec![Card::Person { id: *id, note: None }],
            (true, Sender::Team(id)) => vec![Card::Team { id: *id, note: None }],
            _ => Vec::new(),
        };
        Story {
            kind: d.kind,
            from: d.from.clone(),
            subject: Words::One(subject),
            body: vec![Block {
                title: None,
                text: Words::One(body),
                image: d.picture.clone(),
                caption: None,
            }],
            cards,
            important: d.important,
            ..Story::default()
        }
    }

    fn desk_send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let story = self.desk_story(cx);
        if self.inbox_change(|c, root| c.post(&story, root), cx) {
            let d = &mut self.save_editor.desk;
            d.subject.update(cx, |s, cx| s.set_value("", window, cx));
            d.body.update(cx, |s, cx| s.set_value("", window, cx));
            d.writing = false;
            post(Notification::success(tr("Added to the inbox.")), cx);
        }
    }

    fn desk_orphans(&mut self, cx: &mut Context<Self>) {
        let d = &mut self.save_editor.desk;
        d.orphans = match (d.orphans.is_some(), self.save_editor.folder.as_ref()) {
            (true, _) | (false, None) => None,
            (false, Some(saves)) => Some(strings::orphans(&self.store.root, saves)),
        };
        cx.notify();
    }

    fn desk_cleanup(&mut self, cx: &mut Context<Self>) {
        let Some(gone) = self.save_editor.desk.orphans.take() else {
            return;
        };
        match strings::cleanup(&self.store.root, &gone) {
            Ok(to) => post(
                Notification::success(trf!("Moved to {folder}", folder = to.display().to_string())),
                cx,
            ),
            Err(e) => post(Notification::warning(e.to_string()), cx),
        }
        cx.notify();
    }

    pub(super) fn career_inbox(&mut self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        if self.save_editor.open.as_ref().is_some_and(|o| o.inbox.stale) {
            self.inbox_read();
        }
        let words = names::terms(self.save_editor.search.read(cx).value().trim());
        let Some(open) = self.save_editor.open.as_ref() else {
            return div().into_any_element();
        };
        if let Some(trouble) = open.inbox.trouble.clone() {
            return EmptyState::new(IconName::CircleAlert, tr("The inbox couldn't be read"))
                .body(trouble)
                .into_any_element();
        }
        let editable = self.save_editor.editable();
        let desk = &self.save_editor.desk;
        let unread = open.inbox.mails.iter().filter(|m| m.unread).count();
        let read_deletable: Vec<Category> = Category::ALL
            .iter()
            .copied()
            .filter(|c| {
                open.inbox
                    .mails
                    .iter()
                    .any(|m| !m.unread && !m.pinned && m.kept.is_none() && m.categories.contains(c))
            })
            .collect();
        let count = trn(open.inbox.mails.len(), "{count} mail", "{count} mails");
        let bar = h_flex()
            .gap(px(8.))
            .flex_wrap()
            .child(div().text_size(font_px(13.)).text_color(p.text_muted).child(trf!(
                "{count} · {unread} unread",
                count = count,
                unread = unread
            )))
            .child(div().flex_1())
            .child(
                Button::new("desk-write")
                    .primary()
                    .tap_sm()
                    .icon(IconName::SquarePen)
                    .label(tr("Write a story"))
                    .selected(desk.writing)
                    .disabled(!editable)
                    .on_click(cx.listener(|this, _, _, cx| {
                        let d = &mut this.save_editor.desk;
                        d.writing = !d.writing;
                        cx.notify();
                    })),
            )
            .child(
                Button::new("desk-bin")
                    .ghost()
                    .tap_sm()
                    .icon(IconName::Trash)
                    .label(trf!("Deleted ({count})", count = open.inbox.bin.len()))
                    .selected(desk.show_bin)
                    .on_click(cx.listener(|this, _, _, cx| {
                        let d = &mut this.save_editor.desk;
                        d.show_bin = !d.show_bin;
                        cx.notify();
                    })),
            )
            .child(
                Button::new("desk-orphans")
                    .ghost()
                    .tap_sm()
                    .icon(IconName::BrushCleaning)
                    .label(tr("Deleted careers' texts"))
                    .selected(desk.orphans.is_some())
                    .on_click(cx.listener(|this, _, _, cx| this.desk_orphans(cx))),
            );
        let clear = (!read_deletable.is_empty()).then(|| {
            let mut row = h_flex().gap(px(6.)).flex_wrap().items_center().child(
                div()
                    .text_size(font_px(12.))
                    .text_color(p.text_placeholder)
                    .child(tr("Clear read mail:")),
            );
            for c in read_deletable {
                row = row.child(
                    Chip::new(format!("desk-clear-{}", c.name()), names::spaced(c.name())).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.inbox_change(|career, root| career.clear(c, root), cx);
                        }),
                    ),
                );
            }
            row
        });
        let mails: Vec<Mail> = open
            .inbox
            .mails
            .iter()
            .filter(|m| mail_matches(m, &words))
            .cloned()
            .collect();
        let letter = open.inbox.letter.clone();
        let rows: Vec<AnyElement> = mails
            .iter()
            .map(|m| {
                let shown = letter.as_ref().filter(|l| l.mail.id == m.id);
                self.inbox_row(m, shown, editable, p, cx)
            })
            .collect();
        let empty = rows.is_empty().then(|| {
            EmptyState::new(IconName::Inbox, tr("No mail"))
                .body(tr("Mail the career gets, and stories you write, show here."))
        });
        let composer = desk.writing.then(|| self.desk_composer(p, cx));
        let orphans = self
            .save_editor
            .desk
            .orphans
            .clone()
            .map(|o| self.desk_orphans_panel(o, p, cx));
        let bin = self.save_editor.desk.show_bin.then(|| self.inbox_bin(p, cx));
        v_flex()
            .size_full()
            .scroll_in_frame("career-inbox")
            .pr(px(SCROLLBAR_GAP))
            .gap(px(12.))
            .pb(px(20.))
            .child(bar)
            .children(composer)
            .children(orphans)
            .children(bin)
            .children(clear)
            .children(empty)
            .child(v_flex().gap(px(6.)).children(rows))
            .into_any_element()
    }

    fn inbox_row(
        &self,
        m: &Mail,
        letter: Option<&Letter>,
        editable: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = m.id;
        let face = m.from_staff.and_then(|s| {
            self.save_editor
                .open
                .as_ref()
                .and_then(|o| o.pictures.faces.get(&s))
        });
        let unread = m.unread;
        let kept = m.kept.clone();
        let tags: Vec<AnyElement> = m
            .categories
            .iter()
            .map(|c| tag(names::spaced(c.name()), p).into_any_element())
            .collect();
        let head = h_flex()
            .id(SharedString::from(format!("inbox-mail-{id}")))
            .gap(px(12.))
            .p(px(12.))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| this.inbox_open(id, cx)))
            .child(
                div()
                    .size(px(8.))
                    .rounded_full()
                    .flex_shrink_0()
                    .when(unread, |d| d.bg(p.accent)),
            )
            .child(crate::ui::face(face, &m.from, &m.from, 34., p))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(font_px(14.))
                            .truncate()
                            .when(unread, |d| d.font_weight(FontWeight::SEMIBOLD))
                            .child(m.subject.clone()),
                    )
                    .child(
                        h_flex()
                            .gap(px(6.))
                            .text_size(font_px(12.))
                            .text_color(p.text_muted)
                            .child(m.from.clone())
                            .child("·")
                            .child(names::shown(m.day))
                            .children(
                                wait_note(m).map(|w| div().text_color(p.warning).child(format!("· {w}"))),
                            ),
                    ),
            )
            .child(h_flex().gap(px(4.)).children(tags))
            .child(
                h_flex()
                    .gap(px(2.))
                    .child(
                        Button::new(SharedString::from(format!("inbox-read-{id}")))
                            .ghost()
                            .tap_sm()
                            .icon(if unread {
                                IconName::MailOpen
                            } else {
                                IconName::Mail
                            })
                            .tooltip(if unread {
                                tr("Mark read")
                            } else {
                                tr("Mark unread")
                            })
                            .disabled(!editable)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.inbox_change(|c, _| c.mark_read(&[id], unread), cx);
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("inbox-delete-{id}")))
                            .ghost()
                            .tap_sm()
                            .icon(IconName::Trash)
                            .tooltip(match &kept {
                                Some(_) => tr("The game still needs this mail"),
                                None => tr("Delete"),
                            })
                            .disabled(!editable || kept.is_some())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.inbox_change(|c, root| c.delete_mail(&[id], root), cx);
                            })),
                    ),
            );
        v_flex()
            .rounded(px(8.))
            .border_1()
            .border_color(if letter.is_some() {
                p.accent
            } else {
                p.border_variant
            })
            .bg(p.surface)
            .child(head)
            .children(letter.map(|l| self.inbox_letter(l, kept.as_deref(), p)))
            .into_any_element()
    }

    fn inbox_letter(&self, l: &Letter, kept: Option<&str>, p: Palette) -> AnyElement {
        let mut body = v_flex()
            .px(px(12.))
            .pb(px(14.))
            .pl(px(66.))
            .gap(px(10.))
            .text_size(font_px(13.));
        if let Some(role) = &l.role {
            body = body.child(div().text_color(p.text_muted).child(role.clone()));
        }
        for s in &l.sections {
            let mut part = v_flex().gap(px(4.));
            if let Some(t) = &s.title {
                part = part.child(div().font_weight(FontWeight::SEMIBOLD).child(t.clone()));
            }
            if let Some(image) = &s.image {
                part = part.child(
                    div()
                        .text_size(font_px(12.))
                        .text_color(p.text_placeholder)
                        .child(trf!("Picture: {path}", path = image.clone())),
                );
            }
            part = part.child(div().child(s.text.clone()));
            body = body.child(part);
        }
        if !l.rows.is_empty() {
            let mut cards = v_flex().gap(px(4.));
            if let Some(h) = &l.heading {
                cards = cards.child(label(h.clone(), p));
            }
            for r in &l.rows {
                let value = r
                    .texts
                    .iter()
                    .filter(|t| !t.is_empty())
                    .cloned()
                    .chain(r.values.iter().map(|v| v.to_string()))
                    .collect::<Vec<_>>()
                    .join(" · ");
                cards = cards.child(
                    h_flex()
                        .gap(px(10.))
                        .child(div().w(px(180.)).text_color(p.text_muted).child(r.label.clone()))
                        .child(div().child(value)),
                );
            }
            body = body.child(cards);
        }
        if !l.links.is_empty() {
            body = body.child(
                h_flex()
                    .gap(px(6.))
                    .flex_wrap()
                    .children(l.links.iter().map(|(_, text)| tag(text.clone(), p))),
            );
        }
        if let Some(why) = kept {
            body = body.child(Callout::info(why.to_owned()));
        }
        body.into_any_element()
    }

    fn inbox_bin(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(open) = self.save_editor.open.as_ref() else {
            return div().into_any_element();
        };
        let editable = self.save_editor.editable();
        let in_inbox: Vec<i64> = open.inbox.mails.iter().map(|m| m.id).collect();
        let rows: Vec<AnyElement> = open
            .inbox
            .bin
            .iter()
            .map(|b| {
                let id = b.id;
                h_flex()
                    .gap(px(10.))
                    .py(px(6.))
                    .border_b_1()
                    .border_color(p.border_variant)
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_size(font_px(13.)).truncate().child(b.subject.clone()))
                            .child(
                                div()
                                    .text_size(font_px(12.))
                                    .text_color(p.text_muted)
                                    .child(format!("{} · {}", b.from, names::date(b.day))),
                            ),
                    )
                    .child(
                        Button::new(SharedString::from(format!("inbox-restore-{id}")))
                            .outline()
                            .tap_sm()
                            .icon(IconName::ArchiveRestore)
                            .label(tr("Restore"))
                            .disabled(!editable || in_inbox.contains(&id))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.inbox_change(|c, root| c.restore(id, root), cx);
                            })),
                    )
                    .into_any_element()
            })
            .collect();
        v_flex()
            .p(px(14.))
            .gap(px(6.))
            .rounded(px(8.))
            .border_1()
            .border_color(p.border_variant)
            .bg(p.surface)
            .child(label(tr("DELETED MAIL"), p))
            .when(rows.is_empty(), |d| {
                d.child(
                    div()
                        .text_size(font_px(13.))
                        .text_color(p.text_muted)
                        .child(tr("Nothing deleted.")),
                )
            })
            .children(rows)
            .into_any_element()
    }

    fn desk_orphans_panel(
        &self,
        gone: Vec<strings::Orphan>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let body = match gone.is_empty() {
            true => tr("Every career with texts or deleted mail still has a save.").to_owned(),
            false => tr(
                "These careers have no save left in the saves folder. Their texts and deleted mail can move to a dated folder, where nothing reads them.",
            )
            .to_owned(),
        };
        let rows: Vec<AnyElement> = gone
            .iter()
            .map(|o| {
                div()
                    .text_size(font_px(13.))
                    .child(trf!(
                        "{career}: {texts}, {binned}",
                        career = o.career.clone(),
                        texts = trn(o.texts, "{count} text", "{count} texts"),
                        binned = trn(o.binned, "{count} deleted mail", "{count} deleted mails")
                    ))
                    .into_any_element()
            })
            .collect();
        v_flex()
            .p(px(14.))
            .gap(px(8.))
            .rounded(px(8.))
            .border_1()
            .border_color(p.border_variant)
            .bg(p.surface)
            .child(label(tr("DELETED CAREERS' TEXTS"), p))
            .child(div().text_size(font_px(13.)).text_color(p.text_muted).child(body))
            .children(rows)
            .when(!gone.is_empty(), |d| {
                d.child(
                    h_flex().child(
                        Button::new("desk-cleanup")
                            .outline()
                            .tap_sm()
                            .icon(IconName::Archive)
                            .label(trn(
                                gone.len(),
                                "Move {count} career aside",
                                "Move {count} careers aside",
                            ))
                            .on_click(cx.listener(|this, _, _, cx| this.desk_cleanup(cx))),
                    ),
                )
            })
            .into_any_element()
    }

    fn desk_composer(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let d = &self.save_editor.desk;
        let Some(open) = self.save_editor.open.as_ref() else {
            return div().into_any_element();
        };
        let subject = d.subject.read(cx).value().trim().to_owned();
        let body = d.body.read(cx).value().trim().to_owned();
        let blocked = unsendable(&subject) || unsendable(&body);
        let ready = !subject.is_empty() && !body.is_empty() && !blocked && self.save_editor.editable();
        let kind = d.kind;
        let from = d.from.clone();
        let sender_chip = |id: String, text: String, sender: Sender, cx: &mut Context<Self>| {
            let on = from == sender;
            Chip::new(id, text)
                .on(on)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.save_editor.desk.from = sender.clone();
                    cx.notify();
                }))
                .into_any_element()
        };
        let mut senders = vec![
            sender_chip(
                "desk-from-swofty".into(),
                tr("Swofty News").into(),
                Sender::Swofty,
                cx,
            ),
            sender_chip("desk-from-fia".into(), tr("FIA").into(), Sender::Fia, cx),
            sender_chip(
                "desk-from-board".into(),
                tr("The board").into(),
                Sender::Board,
                cx,
            ),
        ];
        let people: Vec<Person> = open.inbox.people.clone();
        let drivers: Vec<AnyElement> = people
            .iter()
            .map(|person| {
                sender_chip(
                    format!("desk-from-staff-{}", person.id),
                    person.name.clone(),
                    Sender::Staff(person.id),
                    cx,
                )
            })
            .collect();
        let teams: Vec<(i64, String)> = open
            .teams
            .iter()
            .filter(|t| t.formula == 1)
            .map(|t| (t.id, names::spaced(&names::pretty(&t.name))))
            .collect();
        let team_chips: Vec<AnyElement> = teams
            .iter()
            .map(|(id, name)| {
                sender_chip(
                    format!("desk-from-team-{id}"),
                    name.clone(),
                    Sender::Team(*id),
                    cx,
                )
            })
            .collect();
        senders.extend(team_chips);
        let team_of_sender = match &from {
            Sender::Staff(s) => people.iter().find(|x| x.id == *s).map(|x| x.team),
            Sender::Team(t) => Some(*t),
            _ => open.teams.iter().find(|t| t.player).map(|t| t.id),
        };
        let mut pictures: Vec<(Option<String>, String)> = vec![(None, tr("No picture").to_owned())];
        if let Some(t) = team_of_sender.filter(|t| (1..=10).contains(t)) {
            pictures.push((
                Some(format!("TeamPrincipals/team_{t}_var_1")),
                tr("Team principal").to_owned(),
            ));
        }
        for (path, what) in [
            ("Frontend/StartingGrid", tr("Starting grid")),
            ("Frontend/HQ", tr("Headquarters")),
            ("Logos/Fia", tr("FIA logo")),
            ("Logos/F1White", tr("F1 logo")),
        ] {
            pictures.push((Some(path.to_owned()), what.to_owned()));
        }
        let picked = d.picture.clone();
        let picture_chips: Vec<AnyElement> = pictures
            .into_iter()
            .enumerate()
            .map(|(i, (path, what))| {
                Chip::new(format!("desk-picture-{i}"), what)
                    .on(picked == path)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.save_editor.desk.picture = path.clone();
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        let card_label = match &from {
            Sender::Staff(_) => Some(tr("Add the sender's card")),
            Sender::Team(_) => Some(tr("Add the team's card")),
            _ => None,
        };
        let preview = open
            .career
            .as_ref()
            .filter(|_| ready)
            .and_then(|c| news::preview(c.db(), &self.desk_story(cx)).ok());
        let field =
            |title: &'static str, el: AnyElement| v_flex().gap(px(6.)).child(label(title, p)).child(el);
        v_flex()
            .p(px(16.))
            .gap(px(14.))
            .rounded(px(10.))
            .border_1()
            .border_color(p.accent)
            .bg(p.surface)
            .child(
                h_flex()
                    .gap(px(6.))
                    .child(
                        Chip::new("desk-kind-news", tr("News article"))
                            .on(kind == StoryKind::News)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.save_editor.desk.kind = StoryKind::News;
                                cx.notify();
                            })),
                    )
                    .child(
                        Chip::new("desk-kind-mail", tr("Mail"))
                            .on(kind == StoryKind::Mail)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.save_editor.desk.kind = StoryKind::Mail;
                                cx.notify();
                            })),
                    ),
            )
            .child(field(
                tr("FROM"),
                h_flex()
                    .gap(px(6.))
                    .flex_wrap()
                    .children(senders)
                    .into_any_element(),
            ))
            .when(!drivers.is_empty(), |el| {
                el.child(field(
                    tr("OR A DRIVER"),
                    h_flex()
                        .gap(px(6.))
                        .flex_wrap()
                        .children(drivers)
                        .into_any_element(),
                ))
            })
            .child(field(tr("HEADLINE"), Input::new(&d.subject).into_any_element()))
            .child(field(tr("STORY"), Textarea::new(&d.body).into_any_element()))
            .child(field(
                tr("PICTURE"),
                h_flex()
                    .gap(px(6.))
                    .flex_wrap()
                    .children(picture_chips)
                    .into_any_element(),
            ))
            .child(
                h_flex()
                    .gap(px(20.))
                    .when_some(card_label, |el, text| {
                        el.child(Checkbox::new("desk-card").label(text).checked(d.card).on_change(
                            cx.listener(|this, on: &bool, _, cx| {
                                this.save_editor.desk.card = *on;
                                cx.notify();
                            }),
                        ))
                    })
                    .child(
                        Checkbox::new("desk-important")
                            .label(tr("Important: the game waits until it's read"))
                            .checked(d.important)
                            .on_change(cx.listener(|this, on: &bool, _, cx| {
                                this.save_editor.desk.important = *on;
                                cx.notify();
                            })),
                    ),
            )
            .when(blocked, |el| {
                el.child(Callout::warning(tr(
                    "Text with |, [ or ] can't go into the save yet. Leave those characters out.",
                )))
            })
            .child(
                h_flex()
                    .gap(px(10.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(font_px(12.))
                            .text_color(p.text_muted)
                            .truncate()
                            .children(preview.map(|(who, headline, date)| {
                                trf!(
                                    "{date} · from {who}: {headline}",
                                    date = date,
                                    who = who,
                                    headline = headline
                                )
                            })),
                    )
                    .child(
                        Button::new("desk-cancel")
                            .ghost()
                            .tap_sm()
                            .label(tr("Cancel"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.save_editor.desk.writing = false;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("desk-send")
                            .primary()
                            .tap_sm()
                            .icon(IconName::Send)
                            .label(tr("Add to the inbox"))
                            .disabled(!ready)
                            .on_click(cx.listener(|this, _, window, cx| this.desk_send(window, cx))),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn only_text_the_game_holds_as_a_literal_can_be_sent() {
        assert!(!unsendable(""));
        assert!(!unsendable("Verstappen: we are ready"));
        assert!(unsendable("a [key]"));
        assert!(unsendable("a | b"));
    }
}
