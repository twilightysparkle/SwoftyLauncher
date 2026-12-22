//! The Reports section of Moderation: what players reported about each other, and what staff do about it.

use gpui_kit::assets::IconName;
use gpui_kit::component::WindowExt;
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{Disableable, Icon, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::social::{Report, ReportTarget, UserCard, mock};
use swofty_i18n::{tr, trf};

use super::report::reason_word;
use crate::shell::Shell;
use crate::ui::scale::{font_px, line_px, px};
use crate::ui::theme::{Palette, ScrollArea};
use crate::ui::tokens::space::GUTTER;
use crate::ui::{EmptyState, Pill, Segmented};

/// What staff can do with an open report, as the server names it.
pub(crate) const ACTIONS: &[&str] = &["dismiss", "remove", "mute_24h", "mute_7d", "ban"];

pub(crate) fn action_word(action: &str) -> &'static str {
    match action {
        "dismiss" => tr("Dismiss"),
        "remove" => tr("Remove"),
        "mute_24h" => tr("Mute 24 h"),
        "mute_7d" => tr("Mute 7 days"),
        "ban" => tr("Ban"),
        _ => tr("Closed"),
    }
}

/// What a report's target is, as a short line above the reported text; `addon` is the commented addon's name.
pub(crate) fn target_word(t: &ReportTarget, addon: Option<&str>) -> String {
    match t.kind.as_str() {
        "comment" => match addon.or(t.addon.as_deref()) {
            Some(addon) => trf!("Comment on {addon}", addon = addon),
            None => tr("Comment").to_owned(),
        },
        "room_message" => tr("Room chat message").to_owned(),
        "message" => tr("Direct message").to_owned(),
        _ => tr("Profile").to_owned(),
    }
}

/// The reports list and what is being done to it.
#[derive(Default)]
pub(crate) struct ReportsView {
    /// Showing the closed reports instead of the open ones.
    closed: bool,
    list: Option<Result<Vec<Report>, String>>,
    loading: bool,
    /// The report an action is on its way for.
    acting: Option<String>,
}

impl Shell {
    /// Whether the player sees the Reports section: staff, or a debug build's made-up reports.
    pub(crate) fn reports_staff(&self) -> bool {
        self.account.session.as_ref().is_some_and(|s| s.admin) || super::mock()
    }

    fn reports_load(&mut self, cx: &mut Context<Self>) {
        let closed = self.social.reports.closed;
        if super::mock() {
            self.social.reports.list = Some(Ok(mock::reports(swofty_core::catalog::now_secs())
                .reports
                .into_iter()
                .filter(|r| (r.state == "closed") == closed)
                .collect()));
            return;
        }
        let Some(client) = super::client(self) else {
            return;
        };
        self.social.reports.loading = true;
        cx.spawn(async move |this, cx| {
            let state = if closed { "closed" } else { "open" };
            let got = cx
                .background_executor()
                .spawn(async move { client.reports(state) })
                .await;
            this.update(cx, |s, cx| {
                let view = &mut s.social.reports;
                view.loading = false;
                if view.closed == closed {
                    view.list = Some(got.map(|r| r.reports).map_err(|e| e.to_string()));
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn reports_show(&mut self, closed: bool, cx: &mut Context<Self>) {
        let view = &mut self.social.reports;
        if view.closed != closed || view.list.is_none() {
            view.closed = closed;
            view.list = None;
            self.reports_load(cx);
        }
        cx.notify();
    }

    fn reports_act(&mut self, id: String, action: &'static str, cx: &mut Context<Self>) {
        if self.social.reports.acting.is_some() {
            return;
        }
        let close = |view: &mut ReportsView, id: &str| {
            if let Some(Ok(list)) = view.list.as_mut() {
                list.retain(|r| r.id != id);
            }
        };
        if super::mock() {
            close(&mut self.social.reports, &id);
            cx.notify();
            return;
        }
        let Some(client) = super::client(self) else {
            return;
        };
        self.social.reports.acting = Some(id.clone());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let report = id.clone();
            let done = cx
                .background_executor()
                .spawn(async move { client.act_on_report(&report, action) })
                .await;
            this.update(cx, |s, cx| {
                s.social.reports.acting = None;
                match done {
                    Ok(_) => close(&mut s.social.reports, &id),
                    Err(e) => s
                        .account
                        .toasts
                        .push(crate::shell::notices::Notification::error(e.to_string())),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn reports_ban(&mut self, report: &Report, window: &mut Window, cx: &mut Context<Self>) {
        let name = report
            .target
            .user
            .as_ref()
            .map_or_else(String::new, |u| u.name.clone());
        let id = report.id.clone();
        let shell = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let (shell, id) = (shell.clone(), id.clone());
            alert
                .title(trf!("Ban {name}?", name = name))
                .description(tr(
                    "They can't use the launcher's online features until a moderator lifts the ban.",
                ))
                .ok_text(tr("Ban"))
                .ok_variant(ButtonVariant::Danger)
                .show_cancel(true)
                .on_ok(move |_, _, cx| {
                    shell
                        .update(cx, |s, cx| s.reports_act(id.clone(), "ban", cx))
                        .ok();
                    true
                })
        });
    }

    /// The Reports section: Open and Closed, and a card for each report.
    pub(crate) fn reports_section(&mut self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        if self.social.reports.list.is_none() && !self.social.reports.loading {
            self.reports_load(cx);
        }
        let view = &self.social.reports;
        let closed = view.closed;
        let shell = cx.entity().downgrade();
        let (open_shell, closed_shell) = (shell.clone(), shell);
        let switch = Segmented::new("reports-state", p)
            .item(tr("Open"), !closed, move |_, cx| {
                open_shell.update(cx, |s, cx| s.reports_show(false, cx)).ok();
            })
            .item(tr("Closed"), closed, move |_, cx| {
                closed_shell.update(cx, |s, cx| s.reports_show(true, cx)).ok();
            });
        let count = match &view.list {
            Some(Ok(list)) => match (closed, list.len()) {
                (false, 0) => tr("Nothing waiting").to_owned(),
                (false, n) => trf!("{count} waiting", count = n),
                (true, n) => trf!("{count} closed", count = n),
            },
            _ => String::new(),
        };
        let bar = h_flex()
            .px(px(GUTTER))
            .pb(px(12.))
            .gap(px(12.))
            .items_center()
            .child(switch)
            .child(
                div()
                    .text_size(font_px(13.))
                    .text_color(p.text_muted)
                    .child(count),
            )
            .child(div().flex_1())
            .child(
                Button::new("reports-refresh")
                    .ghost()
                    .small()
                    .icon(IconName::RefreshCw)
                    .tooltip(tr("Refresh"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.social.reports.list = None;
                        this.reports_load(cx);
                        cx.notify();
                    })),
            );
        let body = match &view.list {
            None => h_flex()
                .justify_center()
                .pt(px(60.))
                .child(Spinner::new().with_size(px(24.)).color(p.text_muted))
                .into_any_element(),
            Some(Err(e)) => EmptyState::new(IconName::CloudOff, tr("Couldn't load the reports"))
                .body(e.clone())
                .into_any_element(),
            Some(Ok(list)) if list.is_empty() => EmptyState::new(
                IconName::ShieldCheck,
                if closed {
                    tr("No closed reports")
                } else {
                    tr("No open reports")
                },
            )
            .body(tr(
                "Reports about comments, room chat, messages and people show up here.",
            ))
            .into_any_element(),
            Some(Ok(list)) => {
                let list = list.clone();
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .scroll_y("reports-list")
                    .px(px(GUTTER))
                    .pb(px(24.))
                    .gap(px(10.))
                    .children(list.iter().map(|r| self.report_card(r, p, cx)))
                    .into_any_element()
            }
        };
        v_flex()
            .flex_1()
            .min_h_0()
            .child(bar)
            .child(body)
            .into_any_element()
    }

    fn report_person(&self, card: Option<&UserCard>, size: f32, p: Palette) -> Div {
        match card {
            Some(u) => self.social_face(u, size, p),
            None => div().size(px(size)).rounded_full().bg(p.elevated),
        }
    }

    fn report_card(&self, r: &Report, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let target = r.target.user.as_ref();
        let name = target.map_or_else(|| tr("Someone").to_owned(), |u| u.name.clone());
        let handle = target.map(|u| format!("@{}", u.handle)).filter(|h| h.len() > 1);
        let reporter = r
            .reporter
            .as_ref()
            .map_or_else(|| tr("Someone").to_owned(), |u| u.name.clone());
        let when = crate::ui::format::ago_since(r.at as f64);
        let acting = self.social.reports.acting.as_deref() == Some(r.id.as_str());
        let open_target = target.map(|u| u.id.clone());
        let addon_name = r
            .target
            .addon
            .as_deref()
            .and_then(|id| self.browser.find(id))
            .map(|a| a.name.as_str());
        let head = h_flex()
            .gap(px(10.))
            .items_center()
            .child(self.report_person(target, 32., p))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        h_flex()
                            .gap(px(8.))
                            .items_center()
                            .child(
                                div()
                                    .id(SharedString::from(format!("report-target-{}", r.id)))
                                    .text_size(font_px(14.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .cursor_pointer()
                                    .hover(|s| s.underline())
                                    .child(name)
                                    .when_some(open_target, |d, id| {
                                        d.on_click(cx.listener(move |this, _, _, cx| {
                                            this.open_profile(Some(id.clone()), cx)
                                        }))
                                    }),
                            )
                            .children(
                                handle
                                    .map(|h| div().text_size(font_px(12.)).text_color(p.text_muted).child(h)),
                            )
                            .child(Pill::new(reason_word(&r.reason)).tone(crate::ui::tokens::Tone::Error)),
                    )
                    .child(div().text_size(font_px(12.)).text_color(p.text_muted).child(trf!(
                        "Reported by {name} · {when}",
                        name = reporter,
                        when = when
                    ))),
            )
            .child(
                div()
                    .text_size(font_px(11.))
                    .text_color(p.text_placeholder)
                    .child(target_word(&r.target, addon_name)),
            );
        let quote = (!r.target.text.trim().is_empty()).then(|| {
            div()
                .pl(px(12.))
                .py(px(6.))
                .border_l_2()
                .border_color(p.border)
                .text_size(font_px(13.))
                .line_height(line_px(19.))
                .text_color(p.text)
                .child(r.target.text.clone())
        });
        let note = (!r.note.trim().is_empty()).then(|| {
            h_flex()
                .gap(px(6.))
                .items_start()
                .text_size(font_px(12.))
                .text_color(p.text_muted)
                .child(
                    Icon::new(IconName::StickyNote)
                        .size(px(13.))
                        .text_color(p.text_placeholder),
                )
                .child(trf!("Note: {note}", note = r.note))
        });
        let actions = if r.state == "closed" {
            let by = r.closed_by.as_ref().map_or_else(String::new, |u| u.name.clone());
            let did = r.action.as_deref().map_or(tr("Closed"), action_word);
            h_flex()
                .gap(px(6.))
                .items_center()
                .text_size(font_px(12.))
                .text_color(p.text_muted)
                .child(
                    Icon::new(IconName::CircleCheck)
                        .size(px(13.))
                        .text_color(p.success),
                )
                .child(if by.is_empty() {
                    did.to_owned()
                } else {
                    trf!("{action} by {name}", action = did, name = by)
                })
        } else {
            let report = r.clone();
            h_flex()
                .gap(px(6.))
                .flex_wrap()
                .children(ACTIONS.iter().map(|action| {
                    let (id, action) = (r.id.clone(), *action);
                    let report = report.clone();
                    let b = Button::new(SharedString::from(format!("report-{}-{action}", r.id)))
                        .small()
                        .label(action_word(action))
                        .disabled(acting);
                    match action {
                        "ban" => b.danger().on_click(
                            cx.listener(move |this, _, window, cx| this.reports_ban(&report, window, cx)),
                        ),
                        "dismiss" => b.ghost().on_click(
                            cx.listener(move |this, _, _, cx| this.reports_act(id.clone(), action, cx)),
                        ),
                        _ => b.outline().on_click(
                            cx.listener(move |this, _, _, cx| this.reports_act(id.clone(), action, cx)),
                        ),
                    }
                }))
                .when(acting, |d| {
                    d.child(Spinner::new().with_size(px(16.)).color(p.text_muted))
                })
        };
        v_flex()
            .p(px(14.))
            .gap(px(10.))
            .rounded(px(8.))
            .border_1()
            .border_color(p.border_variant)
            .bg(p.surface)
            .child(head)
            .children(quote)
            .children(note)
            .child(actions)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn every_action_has_a_word() {
        let words: Vec<_> = ACTIONS.iter().map(|a| action_word(a)).collect();
        assert_eq!(words, ["Dismiss", "Remove", "Mute 24 h", "Mute 7 days", "Ban"]);
    }

    #[test]
    fn targets_say_what_was_reported() {
        let mut t = ReportTarget {
            kind: "comment".into(),
            addon: Some("F1 1990".into()),
            ..ReportTarget::default()
        };
        assert_eq!(target_word(&t, Some("F1 1990")), "Comment on F1 1990");
        t.kind = "room_message".into();
        assert_eq!(target_word(&t, None), "Room chat message");
        t.kind = "user".into();
        assert_eq!(target_word(&t, None), "Profile");
    }
}
