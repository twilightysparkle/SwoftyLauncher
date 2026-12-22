//! The report dialog, shared by profiles, room chat, direct messages and addon comments: a reason, an optional
//! note, then a thank-you.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::radio::Radio;
use gpui_kit::component::{Disableable, Icon, Sizable, h_flex, v_flex};
use gpui_kit::*;
use swofty_core::social::NewReport;
use swofty_i18n::{tr, trf};

use crate::shell::Shell;
use crate::ui::Overlay;
use crate::ui::scale::{font_px, px};
use crate::ui::theme::Palette;

const NOTE_MAX: usize = 300;

/// The reasons a report can give, as the server names them.
pub(crate) const REASONS: &[&str] = &["spam", "harassment", "inappropriate", "other"];

pub(crate) fn reason_word(reason: &str) -> &'static str {
    match reason {
        "spam" => tr("Spam"),
        "harassment" => tr("Harassment"),
        "inappropriate" => tr("Inappropriate"),
        _ => tr("Other"),
    }
}

/// What is being reported: a person, a direct message, a room chat line or a comment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ReportTarget {
    /// `user`, `message`, `room_message` or `comment`.
    pub(crate) kind: &'static str,
    pub(crate) id: String,
    /// Whose it is, for the dialog's title.
    pub(crate) name: String,
}

impl ReportTarget {
    pub(crate) fn user(id: &str, name: &str) -> Self {
        Self {
            kind: "user",
            id: id.to_owned(),
            name: name.to_owned(),
        }
    }

    pub(crate) fn room_message(id: &str, name: &str) -> Self {
        Self {
            kind: "room_message",
            id: id.to_owned(),
            name: name.to_owned(),
        }
    }

    fn title(&self) -> String {
        match self.kind {
            "user" => trf!("Report {name}", name = self.name),
            "comment" => trf!("Report {name}'s comment", name = self.name),
            _ => trf!("Report {name}'s message", name = self.name),
        }
    }
}

/// The open report dialog.
pub(crate) struct ReportDialog {
    target: ReportTarget,
    reason: Option<&'static str>,
    note: Entity<TextareaState>,
    sending: bool,
    sent: bool,
    error: Option<String>,
    _subs: Vec<Subscription>,
}

impl Shell {
    /// Opens the report dialog on `target`.
    pub(crate) fn open_report(&mut self, target: ReportTarget, window: &mut Window, cx: &mut Context<Self>) {
        let note = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(tr("Anything the moderators should know (optional)"))
                .rows(3)
        });
        let sub = cx.subscribe_in(&note, window, |_, _, e: &InputEvent, _, cx| {
            if matches!(e, InputEvent::Change) {
                cx.notify();
            }
        });
        self.social.report = Some(ReportDialog {
            target,
            reason: None,
            note,
            sending: false,
            sent: false,
            error: None,
            _subs: vec![sub],
        });
        cx.notify();
    }

    fn close_report(&mut self, cx: &mut Context<Self>) {
        if self.social.report.as_ref().is_some_and(|r| r.sending) {
            return;
        }
        self.social.report = None;
        cx.notify();
    }

    fn send_report(&mut self, cx: &mut Context<Self>) {
        let Some(r) = self.social.report.as_mut().filter(|r| !r.sending && !r.sent) else {
            return;
        };
        let Some(reason) = r.reason else {
            r.error = Some(tr("Pick a reason.").to_owned());
            cx.notify();
            return;
        };
        let note: String = r.note.read(cx).value().trim().chars().take(NOTE_MAX).collect();
        if super::mock() {
            r.sent = true;
            cx.notify();
            return;
        }
        let report = NewReport {
            target: r.target.kind.to_owned(),
            id: r.target.id.clone(),
            reason: reason.to_owned(),
            note,
        };
        let Some(client) = super::client(self) else {
            return;
        };
        if let Some(r) = self.social.report.as_mut() {
            r.sending = true;
            r.error = None;
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            let done = cx
                .background_executor()
                .spawn(async move { client.report(&report) })
                .await;
            this.update(cx, |s, cx| {
                if let Some(r) = s.social.report.as_mut() {
                    r.sending = false;
                    match done {
                        Ok(_) => r.sent = true,
                        Err(e) => r.error = Some(e.to_string()),
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The report dialog while it is open.
    pub(crate) fn report_dialog(&self, p: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let r = self.social.report.as_ref()?;
        let head = h_flex()
            .items_center()
            .gap(px(12.))
            .child(
                div()
                    .size(px(36.))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(8.))
                    .bg(p.error.opacity(0.14))
                    .child(Icon::new(IconName::Flag).size(px(17.)).text_color(p.error)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(font_px(17.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(r.target.title()),
            )
            .child(
                Button::new("report-close")
                    .ghost()
                    .small()
                    .icon(IconName::X)
                    .disabled(r.sending)
                    .on_click(cx.listener(|this, _, _, cx| this.close_report(cx))),
            );
        let body = if r.sent {
            v_flex()
                .gap(px(16.))
                .items_center()
                .py(px(12.))
                .child(
                    Icon::new(IconName::CircleCheck)
                        .size(px(36.))
                        .text_color(p.success),
                )
                .child(
                    div()
                        .text_size(font_px(15.))
                        .text_center()
                        .child(tr("Thanks, the moderators will take a look.")),
                )
                .child(
                    Button::new("report-done")
                        .primary()
                        .w_full()
                        .label(tr("Done"))
                        .on_click(cx.listener(|this, _, _, cx| this.close_report(cx))),
                )
        } else {
            let note_len = r.note.read(cx).value().chars().count();
            v_flex()
                .gap(px(14.))
                .child(
                    div()
                        .text_size(font_px(13.))
                        .text_color(p.text_muted)
                        .child(tr("What's wrong? Only the moderators see your report.")),
                )
                .child(v_flex().gap(px(10.)).children(REASONS.iter().map(|reason| {
                    let reason = *reason;
                    Radio::new(SharedString::from(format!("report-reason-{reason}")))
                        .label(reason_word(reason))
                        .checked(r.reason == Some(reason))
                        .disabled(r.sending)
                        .on_change(cx.listener(move |this, _: &bool, _, cx| {
                            if let Some(r) = this.social.report.as_mut() {
                                r.reason = Some(reason);
                                r.error = None;
                                cx.notify();
                            }
                        }))
                })))
                .child(
                    v_flex()
                        .gap(px(4.))
                        .child(Textarea::new(&r.note).disabled(r.sending))
                        .child(
                            div()
                                .text_size(font_px(12.))
                                .text_color(if note_len > NOTE_MAX {
                                    p.error
                                } else {
                                    p.text_placeholder
                                })
                                .child(format!("{note_len}/{NOTE_MAX}")),
                        ),
                )
                .children(
                    r.error
                        .clone()
                        .map(|e| div().text_size(font_px(13.)).text_color(p.error).child(e)),
                )
                .child(
                    h_flex()
                        .gap(px(8.))
                        .justify_end()
                        .child(
                            Button::new("report-cancel")
                                .outline()
                                .label(tr("Cancel"))
                                .disabled(r.sending)
                                .on_click(cx.listener(|this, _, _, cx| this.close_report(cx))),
                        )
                        .child(
                            Button::new("report-send")
                                .danger()
                                .label(if r.sending {
                                    tr("Sending…")
                                } else {
                                    tr("Send report")
                                })
                                .disabled(r.sending || r.reason.is_none())
                                .on_click(cx.listener(|this, _, _, cx| this.send_report(cx))),
                        ),
                )
        };
        let card = v_flex()
            .w(px(420.))
            .max_w_full()
            .gap(px(16.))
            .p(px(24.))
            .rounded(px(12.))
            .bg(p.surface)
            .border_1()
            .border_color(p.border_variant)
            .child(head)
            .child(body);
        let shell = cx.entity().downgrade();
        Some(
            Overlay::new("report-dialog")
                .below_title_bar()
                .on_dismiss(move |_, cx| {
                    shell.update(cx, |s, cx| s.close_report(cx)).ok();
                })
                .child(card)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn every_reason_has_a_word() {
        let words: Vec<_> = REASONS.iter().map(|r| reason_word(r)).collect();
        assert_eq!(words, ["Spam", "Harassment", "Inappropriate", "Other"]);
    }

    #[test]
    fn titles_name_whose_it_is() {
        assert_eq!(ReportTarget::user("1", "Jordi").title(), "Report Jordi");
        assert_eq!(
            ReportTarget::room_message("c_1", "Jordi").title(),
            "Report Jordi's message"
        );
    }
}
