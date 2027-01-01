//! The Comments tab: the composer, the sort, the thread with its replies, and the per-comment actions.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Disableable, Icon, WindowExt, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::catalog::Addon;
use swofty_core::social::comments::{MAX_BODY, Sort};
use swofty_core::social::{Badge, Comment};
use swofty_i18n::{tr, trf, trn};

use super::Load;
use super::thread::{Act, acts, counter, links, moderates, postable};
use crate::features::social::report::ReportTarget;
use crate::shell::Shell;
use crate::ui::Answers;
use crate::ui::kit::{Btn, DisplayText};
use crate::ui::motion::{Enter, Motion};
use crate::ui::scale::{Hit, font_px, line_px, px};
use crate::ui::theme::Palette;
use crate::ui::{Callout, EmptyState, Segmented, format};

/// How far replies sit in from their comment.
const REPLY_INDENT: f32 = 58.;
const AVATAR: f32 = 44.;
const REPLY_AVATAR: f32 = 34.;
/// How far below the page's top a marked comment lands.
const COMMENT_MARGIN: f32 = 120.;
/// How far below the page's top the comments land when the header's count is clicked.
const SECTION_MARGIN: f32 = 12.;

/// Who is looking at the thread, which decides each comment's actions.
struct Viewer {
    me: Option<String>,
    moderator: bool,
}

/// Asks before leaving the launcher for `url`, then opens it in the browser.
fn confirm_link(url: String, window: &mut Window, cx: &mut App) {
    window.open_alert_dialog(cx, move |alert, _, _| {
        let url = url.clone();
        alert
            .title(tr("Leave the launcher?"))
            .description(trf!("This opens {link} in your browser.", link = url))
            .footer(Answers::new(tr("Open link")))
            .on_ok(move |_, _, cx| {
                cx.open_url(&url);
                true
            })
    });
}

/// `body` with its web links underlined; a click asks before opening one.
fn body_text(id: &str, body: &str, p: Palette) -> AnyElement {
    let ranges = links(body);
    let styled = StyledText::new(body.to_owned()).with_highlights(ranges.iter().map(|r| {
        (
            r.clone(),
            HighlightStyle {
                color: Some(p.accent_hover),
                underline: Some(UnderlineStyle {
                    thickness: gpui_kit::px(1.),
                    color: Some(p.accent_hover.opacity(0.5)),
                    wavy: false,
                }),
                ..HighlightStyle::default()
            },
        )
    }));
    if ranges.is_empty() {
        return styled.into_any_element();
    }
    let urls: Vec<String> = ranges.iter().map(|r| body[r.clone()].to_owned()).collect();
    InteractiveText::new(SharedString::from(format!("comment-body-{id}")), styled)
        .on_click(ranges, move |ix, window, cx| {
            if let Some(url) = urls.get(ix) {
                confirm_link(url.clone(), window, cx);
            }
        })
        .into_any_element()
}

fn role_chip(c: &Comment, p: Palette) -> Option<Div> {
    let chip = |text: &'static str, color: Hsla| {
        div()
            .h(px(18.))
            .px(px(6.))
            .flex()
            .items_center()
            .flex_shrink_0()
            .rounded(px(4.))
            .bg(color.opacity(0.14))
            .text_color(color)
            .text_size(font_px(11.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(text)
    };
    match c.author.role.as_deref() {
        Some("publisher") => Some(chip(tr("Author"), p.accent)),
        Some("staff") => Some(chip(tr("Staff"), p.error)),
        _ if c.author.badges.contains(&Badge::Supporter) => Some(
            div()
                .flex_shrink_0()
                .child(Icon::new(IconName::Heart).size(px(12.)).text_color(p.tab_store)),
        ),
        _ => None,
    }
}

fn link_text(id: impl Into<SharedString>, text: impl Into<SharedString>, p: Palette) -> Stateful<Div> {
    div()
        .id(id.into())
        .flex_shrink_0()
        .text_size(font_px(14.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(p.text_muted)
        .cursor_pointer()
        .hover(move |s| s.text_color(p.text))
        .child(text.into())
}

impl Shell {
    /// The Comments tab of the addon `a`'s page. The page loads the thread before it draws.
    pub(crate) fn comments_tab(&self, a: &Addon, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let staff = self.account.session.as_ref().is_some_and(|s| s.admin);
        let me = self.comment_me();
        let publishes = me.as_deref().is_some_and(|me| self.browser.publishes(me, a));
        let viewer = Viewer {
            moderator: moderates(me.as_deref(), publishes, staff),
            me,
        };
        let c = &self.browser.comments;
        let sort = c.sort;
        let head = h_flex()
            .items_center()
            .gap(px(10.))
            .child(div().display_bold(28.).child(tr("Comments")))
            .when(c.load == Load::Ready, |d| {
                d.child(
                    div()
                        .text_size(font_px(14.))
                        .text_color(p.text_placeholder)
                        .child(trn(
                            c.thread.count as usize,
                            "{count} comment",
                            "{count} comments",
                        )),
                )
            })
            .child(div().flex_1())
            .child(
                Segmented::new("comments-sort", p)
                    .item(tr("Top"), sort == Sort::Top, {
                        let shell = cx.entity().downgrade();
                        move |_, cx| {
                            shell.update(cx, |s, cx| s.sort_comments(Sort::Top, cx)).ok();
                        }
                    })
                    .item(tr("Newest"), sort == Sort::New, {
                        let shell = cx.entity().downgrade();
                        move |_, cx| {
                            shell.update(cx, |s, cx| s.sort_comments(Sort::New, cx)).ok();
                        }
                    }),
            );
        let composer = if self.comment_signed_in() {
            self.comment_composer(p, cx).into_any_element()
        } else {
            self.comment_login(p, cx).into_any_element()
        };
        let error = c.error.clone().map(Callout::error);
        let body = match c.load {
            Load::Idle | Load::Loading => div()
                .py(px(24.))
                .text_size(font_px(13.))
                .text_color(p.text_placeholder)
                .child(tr("Loading comments…"))
                .into_any_element(),
            Load::Unavailable => {
                EmptyState::new(IconName::MessageCircle, tr("Comments aren't available right now"))
                    .body(tr(
                        "The server couldn't be reached, or it doesn't have comments yet.",
                    ))
                    .action({
                        let id = a.id.clone();
                        Button::new("comments-retry")
                            .outline()
                            .tap_sm()
                            .icon(IconName::RefreshCw)
                            .label(tr("Retry"))
                            .on_click(cx.listener(move |this, _, _, cx| this.load_comments(&id, cx)))
                    })
                    .into_any_element()
            }
            Load::Ready if c.thread.top().is_empty() => {
                EmptyState::new(IconName::MessageCircle, tr("No comments yet"))
                    .body(trf!(
                        "Be the first to say what you think of {name}.",
                        name = a.name
                    ))
                    .into_any_element()
            }
            Load::Ready => v_flex()
                .children(
                    c.thread
                        .top()
                        .into_iter()
                        .enumerate()
                        .map(|(i, t)| self.comment_block(t, i, i == 0, &viewer, p, cx)),
                )
                .into_any_element(),
        };
        let more = (c.load == Load::Ready && c.thread.next.is_some()).then(|| {
            h_flex().justify_center().child(
                Button::new("comments-more")
                    .outline()
                    .tap_sm()
                    .label(tr("Load more comments"))
                    .loading(c.more_loading)
                    .disabled(c.more_loading)
                    .on_click(cx.listener(|this, _, _, cx| this.more_comments(cx))),
            )
        });
        v_flex()
            .id("comments")
            .relative()
            .gap(px(16.))
            .px(px(24.))
            .py(px(22.))
            .rounded(px(12.))
            .bg(p.surface)
            .child(head)
            .child(composer)
            .children(error)
            .child(body)
            .children(more)
            .when(c.jump, |d| d.child(self.scroll_here(SECTION_MARGIN, cx)))
            .into_any_element()
    }

    fn comment_composer(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let c = &self.browser.comments;
        let shut = c.muted_line().is_some();
        let text = c.composer.read(cx).value();
        let name = self.account.display_name().unwrap_or_default();
        let me = self.comment_me().unwrap_or_default();
        h_flex()
            .items_start()
            .gap(px(12.))
            .child(crate::ui::face(
                self.account.avatar.as_ref(),
                &me,
                &name,
                AVATAR,
                p,
            ))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(8.))
                    .child(Textarea::new(&c.composer).disabled(c.sending || shut))
                    .children(self.refusal(&c.composer, p))
                    .child(
                        h_flex()
                            .gap(px(10.))
                            .items_center()
                            .child(div().flex_1())
                            .children(counter(&text, MAX_BODY).map(|n| {
                                div()
                                    .text_size(font_px(12.))
                                    .text_color(if text.chars().count() > MAX_BODY {
                                        p.error
                                    } else {
                                        p.text_placeholder
                                    })
                                    .child(n)
                            }))
                            .child(
                                Btn::new("comments-post", tr("Post"), p)
                                    .go()
                                    .disabled(!postable(&text, MAX_BODY) || c.sending || shut)
                                    .on_click(cx.listener(|this, _, _, cx| this.send_comment(None, cx))),
                            ),
                    ),
            )
    }

    fn comment_login(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        h_flex()
            .gap(px(12.))
            .items_center()
            .p(px(14.))
            .rounded(px(10.))
            .bg(p.background)
            .child(
                Icon::new(IconName::MessageCircle)
                    .size(px(18.))
                    .text_color(p.text_muted),
            )
            .child(
                div()
                    .flex_1()
                    .text_size(font_px(13.))
                    .text_color(p.text_muted)
                    .child(tr("Join the conversation about this addon")),
            )
            .child(
                Btn::new("comments-log-in", tr("Log in to comment"), p)
                    .go()
                    .icon(IconName::LogIn)
                    .on_click(cx.listener(|this, _, _, cx| this.open_login_sheet(cx))),
            )
    }

    /// A top-level comment with its replies, "Show more replies" and the reply box.
    fn comment_block(
        &self,
        t: &Comment,
        index: usize,
        first: bool,
        viewer: &Viewer,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let c = &self.browser.comments;
        let replies = c.thread.replies_of(t);
        let hidden = c.thread.hidden_replies(t);
        let loading = c.replies_loading.contains(&t.id);
        let parent = t.id.clone();
        let more = (hidden > 0).then(|| {
            div().pl(px(REPLY_INDENT)).child(
                h_flex()
                    .id(SharedString::from(format!("comment-more-{}", t.id)))
                    .gap(px(6.))
                    .py(px(4.))
                    .items_center()
                    .cursor_pointer()
                    .text_size(font_px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(p.accent)
                    .hover(move |s| s.text_color(p.accent_hover))
                    .child(Icon::new(IconName::CornerDownRight).size(px(12.)))
                    .child(if loading {
                        tr("Loading replies…").to_owned()
                    } else {
                        trn(
                            hidden as usize,
                            "Show {count} more reply",
                            "Show {count} more replies",
                        )
                    })
                    .on_click(cx.listener(move |this, _, _, cx| this.more_replies(&parent, cx))),
            )
        });
        let reply_box = (c.replying.as_deref() == Some(t.id.as_str())).then(|| self.reply_box(&t.id, p, cx));
        v_flex()
            .py(px(12.))
            .gap(px(10.))
            .when(!first, |d| d.border_t_1().border_color(p.border_variant))
            .child(self.comment_row(t, false, viewer, p, cx))
            .when(!replies.is_empty(), |d| {
                d.child(
                    v_flex()
                        .pl(px(REPLY_INDENT))
                        .gap(px(10.))
                        .children(replies.into_iter().map(|r| {
                            div()
                                .child(self.comment_row(r, true, viewer, p, cx))
                                .enter(format!("comment-enter-{}", r.id), Enter::RISE)
                        })),
                )
            })
            .children(more)
            .children(reply_box)
            .enter_nth(format!("comment-enter-{}", t.id), index, Enter::RISE)
    }

    fn reply_box(&self, parent: &str, p: Palette, cx: &mut Context<Self>) -> Div {
        let c = &self.browser.comments;
        let shut = c.muted_line().is_some();
        let text = c.reply.read(cx).value();
        let target = parent.to_owned();
        v_flex()
            .pl(px(REPLY_INDENT))
            .gap(px(8.))
            .child(Textarea::new(&c.reply).disabled(c.sending || shut))
            .children(self.refusal(&c.reply, p))
            .child(
                h_flex()
                    .gap(px(8.))
                    .items_center()
                    .child(div().flex_1())
                    .children(counter(&text, MAX_BODY).map(|n| {
                        div()
                            .text_size(font_px(12.))
                            .text_color(p.text_placeholder)
                            .child(n)
                    }))
                    .child(
                        Button::new("comment-reply-cancel")
                            .ghost()
                            .tap_sm()
                            .label(tr("Cancel"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.browser.comments.replying = None;
                                cx.notify();
                            })),
                    )
                    .child(
                        Btn::new("comment-reply-send", tr("Reply"), p)
                            .go()
                            .disabled(!postable(&text, MAX_BODY) || c.sending || shut)
                            .on_click(
                                cx.listener(move |this, _, _, cx| {
                                    this.send_comment(Some(target.clone()), cx)
                                }),
                            ),
                    ),
            )
    }

    fn comment_row(
        &self,
        c: &Comment,
        reply: bool,
        viewer: &Viewer,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let state = &self.browser.comments;
        let marked = state.highlight.as_deref() == Some(c.id.as_str());
        let name = if c.author.name.trim().is_empty() {
            c.author.handle.clone()
        } else {
            c.author.name.clone()
        };
        let face = crate::ui::face(
            c.author.avatar.as_ref().and_then(|u| self.browser.avatars.get(u)),
            &c.author.id,
            &name,
            if reply { REPLY_AVATAR } else { AVATAR },
            p,
        );
        let opens = !c.author.id.is_empty() && !c.deleted;
        let profile = |id: String| {
            cx.listener(move |this: &mut Shell, _: &ClickEvent, _, cx| {
                this.open_profile(Some(id.clone()), cx)
            })
        };
        let face = div()
            .id(SharedString::from(format!("comment-face-{}", c.id)))
            .flex_shrink_0()
            .child(face)
            .when(opens, |d| {
                d.cursor_pointer().on_click(profile(c.author.id.clone()))
            });
        let who = div()
            .id(SharedString::from(format!("comment-author-{}", c.id)))
            .min_w_0()
            .truncate()
            .text_size(font_px(15.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(if c.deleted { p.text_muted } else { p.text })
            .child(name)
            .when(opens, |d| {
                d.cursor_pointer()
                    .hover(move |s| s.text_color(p.accent).underline())
                    .on_click(profile(c.author.id.clone()))
            });
        let when = format::ago_since(c.at as f64);
        let head = h_flex()
            .gap(px(6.))
            .items_center()
            .min_w_0()
            .child(who)
            .children(role_chip(c, p))
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(font_px(12.))
                    .text_color(p.text_placeholder)
                    .child(when),
            )
            .when(c.edited_at.is_some() && !c.deleted, |d| {
                d.child(
                    div()
                        .flex_shrink_0()
                        .text_size(font_px(12.))
                        .text_color(p.text_placeholder)
                        .child(tr("(edited)")),
                )
            });
        let editing = state.editing.as_deref() == Some(c.id.as_str());
        let body = if c.deleted {
            div()
                .text_size(font_px(13.))
                .italic()
                .text_color(p.text_placeholder)
                .child(tr("Comment removed"))
                .into_any_element()
        } else if editing {
            self.edit_box(p, cx).into_any_element()
        } else {
            div()
                .text_size(font_px(15.))
                .line_height(line_px(23.))
                .text_color(p.text.opacity(0.9))
                .child(body_text(&c.id, &c.body, p))
                .into_any_element()
        };
        let actions = (!c.deleted && !editing).then(|| self.comment_actions(c, viewer, p, cx));
        let pinned = (c.pinned && !reply).then(|| {
            h_flex()
                .gap(px(5.))
                .items_center()
                .text_size(font_px(12.))
                .text_color(p.text_muted)
                .child(Icon::new(IconName::Pin).size(px(12.)).text_color(p.accent))
                .child(tr("Pinned by the author"))
        });
        let row = h_flex()
            .id(SharedString::from(format!("comment-{}", c.id)))
            .items_start()
            .gap(px(12.))
            .when(marked, |d| {
                d.p(px(8.))
                    .m(px(-8.))
                    .rounded(px(8.))
                    .bg(p.accent.opacity(0.08))
                    .border_1()
                    .border_color(p.accent.opacity(0.45))
            })
            .child(face)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(4.))
                    .children(pinned)
                    .child(head)
                    .child(body)
                    .children(actions),
            );
        if marked && state.scroll_to {
            return div()
                .relative()
                .child(row)
                .child(self.scroll_here(COMMENT_MARGIN, cx))
                .into_any_element();
        }
        row.into_any_element()
    }

    fn edit_box(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let c = &self.browser.comments;
        let shut = c.muted_line().is_some();
        let text = c.edit.read(cx).value();
        v_flex()
            .pt(px(2.))
            .gap(px(8.))
            .child(Textarea::new(&c.edit).disabled(c.sending || shut))
            .children(self.refusal(&c.edit, p))
            .child(
                h_flex()
                    .gap(px(8.))
                    .items_center()
                    .child(div().flex_1())
                    .children(counter(&text, MAX_BODY).map(|n| {
                        div()
                            .text_size(font_px(12.))
                            .text_color(p.text_placeholder)
                            .child(n)
                    }))
                    .child(
                        Button::new("comment-edit-cancel")
                            .ghost()
                            .tap_sm()
                            .label(tr("Cancel"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.browser.comments.editing = None;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("comment-edit-save")
                            .primary()
                            .tap_sm()
                            .label(tr("Save"))
                            .loading(c.sending)
                            .disabled(!postable(&text, MAX_BODY) || c.sending || shut)
                            .on_click(cx.listener(|this, _, _, cx| this.save_edit(cx))),
                    ),
            )
    }

    /// Under a box: how long a speaking ban keeps it shut, or why the screening refused its text, in red, until
    /// the text changes.
    fn refusal(&self, input: &Entity<TextareaState>, p: Palette) -> Option<Div> {
        let c = &self.browser.comments;
        if let Some(line) = c.muted_line() {
            return Some(
                div()
                    .text_size(font_px(12.))
                    .line_height(line_px(17.))
                    .text_color(p.text_muted)
                    .child(line),
            );
        }
        let (_, message) = c.refused.as_ref().filter(|(id, _)| *id == input.entity_id())?;
        Some(
            div()
                .text_size(font_px(12.))
                .line_height(line_px(17.))
                .text_color(p.error)
                .child(message.clone()),
        )
    }

    /// Like, Reply and the `⋯` menu under a comment.
    fn comment_actions(&self, c: &Comment, viewer: &Viewer, p: Palette, cx: &mut Context<Self>) -> Div {
        let signed_in = viewer.me.is_some();
        let (id, liked) = (c.id.clone(), c.liked);
        let heart = if liked { p.error } else { p.text_placeholder };
        let like = h_flex()
            .id(SharedString::from(format!("comment-like-{}", c.id)))
            .h(px(32.))
            .px(px(9.))
            .ml(px(-9.))
            .gap(px(7.))
            .items_center()
            .rounded(px(7.))
            .text_size(font_px(14.))
            .text_color(if liked { p.text } else { p.text_muted })
            .child(Icon::new(IconName::Heart).size(px(14.)).text_color(heart))
            .when(c.likes > 0, |d| d.child(format::compact(u64::from(c.likes))))
            .map(|d| {
                if signed_in {
                    d.cursor_pointer()
                        .hover(move |s| s.bg(p.hover))
                        .on_click(cx.listener(move |this, _, _, cx| this.like_comment(&id, !liked, cx)))
                } else {
                    d.tooltip(|window, cx| Tooltip::new(tr("Log in to like comments")).build(window, cx))
                }
            });
        let parent = c.parent.clone().unwrap_or_else(|| c.id.clone());
        let reply = signed_in.then(|| {
            link_text(format!("comment-reply-{}", c.id), tr("Reply"), p).on_click(cx.listener(
                move |this, _, window, cx| {
                    let c = &mut this.browser.comments;
                    c.replying = Some(parent.clone());
                    c.reply.update(cx, |s, cx| s.focus(window, cx));
                    cx.notify();
                },
            ))
        });
        let menu = acts(c, viewer.me.as_deref(), viewer.moderator);
        let more = (!menu.is_empty()).then(|| {
            let shell = cx.entity().downgrade();
            let id = c.id.clone();
            let author = c.author.name.clone();
            Button::new(SharedString::from(format!("comment-menu-{}", c.id)))
                .ghost()
                .tap_xs()
                .icon(IconName::Ellipsis)
                .dropdown_menu_with_anchor(Anchor::TopLeft, move |mut list, _, _| {
                    for act in &menu {
                        let (shell, id, author, act) = (shell.clone(), id.clone(), author.clone(), *act);
                        let label = match act {
                            Act::Edit => tr("Edit"),
                            Act::Pin => tr("Pin"),
                            Act::Unpin => tr("Unpin"),
                            Act::Delete => tr("Delete"),
                            Act::Report => tr("Report"),
                        };
                        list = list.item(PopupMenuItem::new(label).on_click(move |_, window, cx| {
                            shell
                                .update(cx, |s, cx| match act {
                                    Act::Edit => s.start_edit(&id, window, cx),
                                    Act::Pin => s.pin_comment(&id, true, cx),
                                    Act::Unpin => s.pin_comment(&id, false, cx),
                                    Act::Delete => s.confirm_delete(&id, window, cx),
                                    Act::Report => {
                                        let target = ReportTarget {
                                            kind: "comment",
                                            id: id.clone(),
                                            name: author.clone(),
                                        };
                                        s.open_report(target, window, cx)
                                    }
                                })
                                .ok();
                        }));
                    }
                    list
                })
        });
        h_flex()
            .gap(px(14.))
            .items_center()
            .child(like)
            .children(reply)
            .children(more)
    }

    /// Scrolls the page so what this fills sits `margin` below the top, once it has been laid out, then stops.
    fn scroll_here(&self, margin: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let handle = self.browser.scroll.clone();
        let view = cx.weak_entity();
        canvas(
            move |bounds, _, cx| {
                let viewport = handle.bounds();
                let offset = handle.offset();
                let to = offset.y - (bounds.origin.y - viewport.origin.y) + px(margin);
                let max = handle.max_offset().y;
                handle.set_offset(point(offset.x, to.min(gpui_kit::px(0.)).max(-max)));
                let view = view.clone();
                cx.defer(move |cx| {
                    view.update(cx, |s, cx| {
                        let c = &mut s.browser.comments;
                        (c.scroll_to, c.jump) = (false, false);
                        cx.notify();
                    })
                    .ok();
                });
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
    }
}
