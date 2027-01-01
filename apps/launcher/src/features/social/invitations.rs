//! Invitations to publish, an addon or in a publisher account: answering one, and reloading the catalog when who
//! publishes what changed.

use gpui_kit::*;
use swofty_core::social::client::InviteRefusal;
use swofty_core::social::{Invitation, Notification};
use swofty_i18n::{tr, trf};

use super::Data;
use crate::features::browser::Browser;
use crate::shell::Shell;
use crate::shell::notices::{Notification as Notice, post};

impl Shell {
    pub(crate) fn publishers_notice(&mut self, n: &Notification, cx: &mut Context<Self>) {
        if n.kind.publishing() && Invitation::of(n.kind).is_none() {
            Browser::refetch_catalog(self, cx);
        }
    }

    /// Accepts or declines the invitation `note` carries; a refusal shows the server's sentence.
    pub(crate) fn answer_invitation(&mut self, note: &Notification, accept: bool, cx: &mut Context<Self>) {
        let Some(invitation) = Invitation::of(note.kind) else {
            return;
        };
        let text = |key: &str| note.data[key].as_str().unwrap_or_default().to_owned();
        let (invite, subject) = (text("invite_id"), text(invitation.subject_key()));
        let group = text("group_name");
        let id = note.id.clone();
        if self.social.mock {
            self.social.read_notification(&id, cx);
            self.social.data.answer_came(invitation, &invite, accept, Ok(()));
            return;
        }
        self.social
            .data
            .answer_invitation(invitation, &invite, Some("pending"));
        cx.notify();
        let sent = invite.clone();
        self.social.call(
            cx,
            move |c| Ok(c.answer_invitation(invitation, &sent, accept)),
            move |shell, result, cx| {
                let outcome = result.unwrap_or_else(|_| Err(InviteRefusal::default()));
                if outcome.as_ref().map_or_else(|refused| refused.gone, |()| true) {
                    shell.social.read_notification(&id, cx);
                }
                match shell
                    .social
                    .data
                    .answer_came(invitation, &invite, accept, outcome)
                {
                    None if accept => {
                        post(Notice::success(joined_text(invitation, &subject, &group)), cx);
                        Browser::refetch_catalog(shell, cx);
                    }
                    None => {}
                    Some(refused) => post(Notice::error(refusal_text(refused)), cx),
                }
            },
        );
    }
}

/// What to tell someone who accepted an invitation to `subject`, for themself or for their `group`.
fn joined_text(invitation: Invitation, subject: &str, group: &str) -> String {
    match invitation {
        Invitation::Copublish if !group.is_empty() => trf!(
            "{group} is now a publisher of {addon}",
            group = group,
            addon = subject
        ),
        Invitation::Copublish => trf!("You're now a publisher of {addon}", addon = subject),
        Invitation::Group => trf!("You're now a member of {group}", group = subject),
    }
}

/// What to tell someone whose answer wasn't taken.
fn refusal_text(refused: InviteRefusal) -> String {
    if refused.signed_out {
        return tr("Your sign-in ran out. Sign in again to answer the invitation.").to_owned();
    }
    refused
        .message
        .unwrap_or_else(|| tr("The server couldn't take your answer. Try again later.").to_owned())
}

impl Data {
    /// Takes the server's word on an answer: a refusal is handed back, and unless the invitation is gone its
    /// buttons come back.
    pub(crate) fn answer_came(
        &mut self,
        invitation: Invitation,
        invite_id: &str,
        accept: bool,
        outcome: Result<(), InviteRefusal>,
    ) -> Option<InviteRefusal> {
        let (answer, refused) = match outcome {
            Ok(()) => (Some(if accept { "accepted" } else { "declined" }), None),
            Err(refused) => (refused.gone.then_some("closed"), Some(refused)),
        };
        self.answer_invitation(invitation, invite_id, answer);
        refused
    }
}
