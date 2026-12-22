use std::time::{Duration, Instant};

use gpui_kit::component::button::Button;
use gpui_kit::component::{Disableable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::games::f1_manager_24::multiplayer::{self as mp, Member, Room};
use swofty_i18n::{tr, trf};

use super::trade_dialog::{Inbox, TradeClosed, TradeDialog};
use crate::features::social::people::Person;
use crate::shell::Shell;
use crate::ui::scale::{Hit, font_px, line_px, px};
use crate::ui::theme::Palette;
use crate::ui::{rail_card, rail_note};

const TRADES_EVERY: Duration = Duration::from_secs(20);

#[derive(Default)]
pub(crate) struct Trading {
    pub(crate) dialog: Option<Entity<TradeDialog>>,
    waiting: usize,
    read: Option<Instant>,
    reading: bool,
    previewed: bool,
}

impl Trading {
    pub(crate) fn recheck(&mut self) {
        self.read = None;
    }
}

impl Shell {
    pub(crate) fn manager_preview_trade(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.manager.trading.dialog.is_some() || self.manager.trading.previewed {
            return;
        }
        self.manager.trading.previewed = true;
        if let Some(dialog) = super::manager_preview::trade_dialog(window, cx) {
            self.manager.trading.dialog = Some(dialog);
        }
    }

    pub(crate) fn manager_open_trade(&mut self, with: &Member, window: &mut Window, cx: &mut Context<Self>) {
        let ask = match self.manager_ask() {
            Ok(a) => a,
            Err(e) => {
                crate::shell::notices::post(crate::shell::notices::Notification::error(e), cx);
                return;
            }
        };
        let (user, name) = (with.user.clone(), with.name.clone());
        let dialog = cx.new(|cx| TradeDialog::new(window, ask.root, ask.token, ask.user, user, name, cx));
        cx.subscribe(&dialog, |this, _, _: &TradeClosed, cx| {
            this.manager.trading.dialog = None;
            this.manager.trading.recheck();
            cx.notify();
        })
        .detach();
        self.manager.trading.dialog = Some(dialog);
        cx.notify();
    }

    pub(crate) fn manager_trades_poll(&mut self, cx: &mut Context<Self>) {
        let t = &self.manager.trading;
        let has_career = self
            .manager
            .view
            .room
            .as_ref()
            .is_some_and(|r| r.career.is_some());
        if !has_career {
            self.manager.trading.waiting = 0;
            return;
        }
        if t.reading || t.dialog.is_some() || t.read.is_some_and(|at| at.elapsed() < TRADES_EVERY) {
            return;
        }
        let Ok(ask) = self.manager_ask() else {
            return;
        };
        let t = &mut self.manager.trading;
        t.reading = true;
        t.read = Some(Instant::now());
        cx.spawn(async move |this, cx| {
            let got = cx
                .background_executor()
                .spawn(async move {
                    let client = mp::load(&ask.root, &ask.token).map_err(|e| e.why)?;
                    client
                        .trades(&ask.token)
                        .map(|t| Inbox::of(&ask.user, &t).waiting())
                })
                .await;
            this.update(cx, |this, cx| {
                let t = &mut this.manager.trading;
                t.reading = false;
                if let Ok(n) = got
                    && n != t.waiting
                {
                    t.waiting = n;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn manager_trade_card(
        &self,
        room: &Room,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let others: Vec<Member> = room
            .members
            .iter()
            .filter(|m| m.user != room.user)
            .cloned()
            .collect();
        if room.team.is_none() || others.is_empty() {
            return None;
        }
        let has_career = room.career.is_some();
        let waiting = self.manager.trading.waiting;
        let card = rail_card(tr("TRADE DRIVERS"), p).when(waiting > 0, |d| {
            d.child(
                div()
                    .text_size(font_px(13.))
                    .text_color(p.warning)
                    .child(trf!("{count} waiting for you", count = waiting)),
            )
        });
        let card = match has_career {
            true => card,
            false => card.child(rail_note(
                tr("Trades open once the host has shared the career."),
                p,
            )),
        };
        let card = card.child(rail_note(tr("Trades take effect at the next day."), p));
        let rows = others.into_iter().enumerate().map(|(i, m)| {
            let block = blocked(&m, has_career);
            let who = Person {
                id: m.user.clone(),
                name: m.name.clone(),
                avatar: None,
                host: m.host,
                friend: false,
                me: false,
            };
            let line = match block {
                Some(Block::NoTeam) => tr("No team yet").to_owned(),
                _ => m
                    .team_name
                    .clone()
                    .unwrap_or_else(|| tr("No team yet").to_owned()),
            };
            let target = m.clone();
            h_flex()
                .gap(px(10.))
                .items_center()
                .child(self.person_avatar("f1m-mp-trade-who", &who, 26., p, cx))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(
                            self.person_name("f1m-mp-trade-who", &who, (13., p.text), p, cx)
                                .font_weight(FontWeight::MEDIUM),
                        )
                        .child(
                            div()
                                .text_size(font_px(12.))
                                .line_height(line_px(16.))
                                .text_color(p.text_muted)
                                .child(line),
                        ),
                )
                .child(
                    Button::new(("f1m-mp-trade", i))
                        .outline()
                        .tap_sm()
                        .label(tr("Trade"))
                        .disabled(block.is_some())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.manager_open_trade(&target, window, cx)
                        })),
                )
        });
        Some(card.children(rows).into_any_element())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Block {
    NoCareer,
    NoTeam,
}

pub(crate) fn blocked(member: &Member, has_career: bool) -> Option<Block> {
    if !has_career {
        return Some(Block::NoCareer);
    }
    match member.team {
        None => Some(Block::NoTeam),
        Some(_) => None,
    }
}
