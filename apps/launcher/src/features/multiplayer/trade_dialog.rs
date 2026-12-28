//! The driver trade dialog of an F1 Manager 2024 room: pick your drivers, theirs and the cash to propose a trade to
//! another player, and answer the trades proposed to you. It is a view of its own: whoever opens it keeps the entity,
//! shows it over the page, and drops it when it emits [`TradeClosed`].
//!
//! ```ignore
//! let dialog = cx.new(|cx| TradeDialog::new(window, root, token, user, with_user, with_name, cx));
//! cx.subscribe(&dialog, |this, _, _: &TradeClosed, cx| { this.trade = None; cx.notify(); }).detach();
//! ```
//!
//! The state and the rules the dialog follows are in [`Draft`] and [`Inbox`], which the tests cover.

use std::collections::BTreeSet;
use std::path::PathBuf;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{Disableable, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::games::f1_manager_24::multiplayer::{self as mp, Trade, TradeDriver, TradeDrivers, trade};
use swofty_i18n::{tr, trf};

use super::manager::sentence;
use super::model::module_why;
use super::room_dialog::dialog_card;
use crate::shell::notices::{Notification, post};
use crate::ui::scale::{font_px, px};
use crate::ui::theme::{Palette, palette};
use crate::ui::tokens::Tone;
use crate::ui::{Callout, Pill, badge, label};

pub(crate) const SIDE_MAX: usize = 3;
pub(crate) const CASH_MAX: i64 = 10_000_000_000;
pub(crate) const HISTORY_SHOWN: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TradeClosed;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    Give,
    Get,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Flow {
    #[default]
    Pay,
    Receive,
}

/// What the player has picked for the trade they are proposing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Draft {
    pub give: BTreeSet<i64>,
    pub get: BTreeSet<i64>,
    pub cash: String,
    pub flow: Flow,
}

impl Draft {
    pub(crate) fn picked(&self, side: Side, staff: i64) -> bool {
        match side {
            Side::Give => self.give.contains(&staff),
            Side::Get => self.get.contains(&staff),
        }
    }

    /// Picks or drops `driver`; a driver the game won't trade now, or a fourth on a side, stays out. Returns whether
    /// anything changed.
    pub(crate) fn toggle(&mut self, side: Side, driver: &TradeDriver) -> bool {
        let set = match side {
            Side::Give => &mut self.give,
            Side::Get => &mut self.get,
        };
        if set.remove(&driver.staff) {
            return true;
        }
        if driver.locked.is_some() || set.len() >= SIDE_MAX {
            return false;
        }
        set.insert(driver.staff)
    }

    /// The cash as the proposal sends it: whole dollars, from the proposer when positive.
    pub(crate) fn cash_amount(&self) -> Result<i64, String> {
        let digits: String = self
            .cash
            .chars()
            .filter(|c| !matches!(c, '$' | ',' | ' ' | '_'))
            .collect();
        if digits.is_empty() {
            return Ok(0);
        }
        let value: i64 = digits
            .parse()
            .map_err(|_| tr("Cash is a whole number of dollars.").to_owned())?;
        if !(0..=CASH_MAX).contains(&value) {
            return Err(tr("That is more cash than a trade can carry.").to_owned());
        }
        Ok(match self.flow {
            Flow::Pay => value,
            Flow::Receive => -value,
        })
    }

    /// Why the trade can't be proposed yet, or nothing when it can.
    pub(crate) fn problem(&self) -> Option<String> {
        if self.give.is_empty() {
            return Some(tr("Pick at least one of your drivers.").to_owned());
        }
        if self.get.is_empty() {
            return Some(tr("Pick at least one of their drivers.").to_owned());
        }
        self.cash_amount().err()
    }
}

/// The trades the player may act on, sorted: what is proposed to them, what they proposed, and what happened to the
/// rest, newest first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Inbox {
    pub incoming: Vec<Trade>,
    pub outgoing: Vec<Trade>,
    pub history: Vec<Trade>,
}

impl Inbox {
    pub(crate) fn of(user: &str, trades: &[Trade]) -> Self {
        let mut inbox = Self::default();
        for t in trades.iter().filter(|t| t.from == user || t.to == user) {
            match (t.status.as_str(), t.to == user) {
                (trade::PROPOSED, true) => inbox.incoming.push(t.clone()),
                (trade::PROPOSED, false) => inbox.outgoing.push(t.clone()),
                _ => inbox.history.push(t.clone()),
            }
        }
        inbox
            .history
            .sort_by_key(|t| std::cmp::Reverse((t.updated_at, t.created_at)));
        inbox.history.truncate(HISTORY_SHOWN);
        inbox
    }

    pub(crate) fn waiting(&self) -> usize {
        self.incoming.len()
    }
}

/// A trade in words for the player `user`: "You give Lewis Hamilton for Lando Norris, and you pay $1,500".
pub(crate) fn describe(t: &Trade, user: &str, names: &dyn Fn(i64) -> String) -> String {
    let list = |ids: &[i64]| {
        ids.iter()
            .map(|id| names(*id))
            .reduce(|first, second| trf!("{first} and {second}", first = first, second = second))
            .unwrap_or_default()
    };
    let (own, other) = match t.from == user {
        true => (&t.give, &t.get),
        false => (&t.get, &t.give),
    };
    let paying = (t.from == user) == (t.cash > 0);
    let cash = match t.cash {
        0 => String::new(),
        c => match paying {
            true => trf!(", and you pay {amount}", amount = money(c.abs())),
            false => trf!(", and you get {amount}", amount = money(c.abs())),
        },
    };
    trf!(
        "You give {own} for {other}{cash}",
        own = list(own),
        other = list(other),
        cash = cash
    )
}

/// `1500000` as `$1,500,000`.
pub(crate) fn money(value: i64) -> String {
    let digits = value.abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    format!("{}${out}", if value < 0 { "-" } else { "" })
}

/// What a trade's status says to `viewer`, who is either its proposer or the player it is proposed to.
pub(crate) fn status_line(t: &Trade, viewer: &str) -> String {
    let receiver = t.to == viewer;
    match t.status.as_str() {
        trade::PROPOSED if receiver => tr("Waiting for your answer").to_owned(),
        trade::PROPOSED => tr("Waiting for an answer").to_owned(),
        trade::ACCEPTED => tr("Accepted: the host makes it at its next sync").to_owned(),
        trade::DECLINED if receiver => tr("You declined").to_owned(),
        trade::DECLINED => tr("Declined").to_owned(),
        trade::WITHDRAWN if receiver => tr("Withdrawn").to_owned(),
        trade::WITHDRAWN => tr("You withdrew it").to_owned(),
        trade::EXPIRED => tr("Nobody answered in time").to_owned(),
        trade::APPLIED if t.text.is_empty() => tr("Done").to_owned(),
        trade::APPLIED => sentence(&t.text),
        trade::REFUSED if t.text.is_empty() => tr("The host's game wouldn't allow it").to_owned(),
        trade::REFUSED => sentence(&t.text),
        other => other.to_owned(),
    }
}

fn tone(t: &Trade) -> Tone {
    match t.status.as_str() {
        trade::APPLIED => Tone::Info,
        trade::REFUSED | trade::DECLINED | trade::EXPIRED => Tone::Error,
        _ => Tone::Info,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Busy {
    Reading,
    Proposing,
    Acting,
}

pub(crate) struct TradeDialog {
    root: PathBuf,
    token: String,
    user: String,
    with_user: String,
    with_name: String,
    drivers: TradeDrivers,
    trades: Vec<Trade>,
    draft: Draft,
    cash: Entity<InputState>,
    busy: Option<Busy>,
    error: Option<String>,
}

impl EventEmitter<TradeClosed> for TradeDialog {}

impl TradeDialog {
    pub(crate) fn new(
        window: &mut Window,
        root: PathBuf,
        token: String,
        user: String,
        with_user: String,
        with_name: String,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self::build(window, root, token, user, with_user, with_name, cx);
        this.read(cx);
        this
    }

    fn build(
        window: &mut Window,
        root: PathBuf,
        token: String,
        user: String,
        with_user: String,
        with_name: String,
        cx: &mut Context<Self>,
    ) -> Self {
        let cash = cx.new(|cx| InputState::new(window, cx).placeholder("0"));
        cx.subscribe(&cash, |this, input, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change) {
                this.draft.cash = input.read(cx).value().to_string();
                cx.notify();
            }
        })
        .detach();
        Self {
            root,
            token,
            user,
            with_user,
            with_name,
            drivers: TradeDrivers::default(),
            trades: Vec::new(),
            draft: Draft::default(),
            cash,
            busy: None,
            error: None,
        }
    }

    pub(crate) fn preview(
        window: &mut Window,
        user: String,
        with_user: String,
        with_name: String,
        drivers: TradeDrivers,
        trades: Vec<Trade>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self::build(
            window,
            PathBuf::new(),
            String::new(),
            user,
            with_user,
            with_name,
            cx,
        );
        this.drivers = drivers;
        this.trades = trades;
        this.draft
            .give
            .insert(this.drivers.mine.first().map_or(0, |d| d.staff));
        this.draft
            .get
            .insert(this.drivers.theirs.first().map_or(0, |d| d.staff));
        this
    }

    fn name_of(&self, staff: i64) -> String {
        self.drivers
            .mine
            .iter()
            .chain(&self.drivers.theirs)
            .find(|d| d.staff == staff)
            .map(|d| d.name.clone())
            .unwrap_or_else(|| format!("#{staff}"))
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        cx.emit(TradeClosed);
    }

    fn run<T: Send + 'static>(
        &mut self,
        busy: Busy,
        job: impl FnOnce(&mp::Client, &str) -> Result<T, String> + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.busy.is_some() {
            return;
        }
        self.busy = Some(busy);
        self.error = None;
        let (root, token) = (self.root.clone(), self.token.clone());
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let client = mp::load(&root, &token).map_err(|e| module_why(&e))?;
                    job(&client, &token)
                })
                .await;
            this.update(cx, |this, cx| {
                this.busy = None;
                match result {
                    Ok(v) => done(this, v, cx),
                    Err(e) => this.error = Some(sentence(&e)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let with = self.with_user.clone();
        self.run(
            Busy::Reading,
            move |client, token| {
                let trades = client.trades(token)?;
                let drivers = client.trade_drivers(&with).unwrap_or_default();
                Ok((trades, drivers))
            },
            |this, (trades, drivers), _| {
                this.trades = trades;
                this.drivers = drivers;
            },
            cx,
        );
    }

    fn propose(&mut self, cx: &mut Context<Self>) {
        if let Some(why) = self.draft.problem() {
            self.error = Some(why);
            cx.notify();
            return;
        }
        let Ok(cash) = self.draft.cash_amount() else {
            return;
        };
        let to = self.with_user.clone();
        let give: Vec<i64> = self.draft.give.iter().copied().collect();
        let get: Vec<i64> = self.draft.get.iter().copied().collect();
        self.run(
            Busy::Proposing,
            move |client, token| client.trade_propose(token, &to, &give, &get, cash, ""),
            |this, t, cx| {
                post(
                    Notification::success(trf!("Trade proposed to {name}.", name = this.with_name.clone())),
                    cx,
                );
                this.trades.push(t);
                this.draft = Draft::default();
            },
            cx,
        );
    }

    fn act(&mut self, id: String, action: &'static str, cx: &mut Context<Self>) {
        self.run(
            Busy::Acting,
            move |client, token| {
                client.trade_act(token, &id, action)?;
                client.trades(token)
            },
            |this, trades, _| this.trades = trades,
            cx,
        );
    }

    fn driver_row(&self, side: Side, d: &TradeDriver, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let on = self.draft.picked(side, d.staff);
        let locked = d.locked.is_some();
        let seat = match d.race {
            true => trf!("Race seat {n}", n = d.pos),
            false => tr("Reserve").to_owned(),
        };
        let line = match &d.locked {
            Some(why) => sentence(why),
            None => trf!(
                "{seat} \u{00b7} {salary} a year \u{00b7} to {end}",
                seat = seat,
                salary = money(d.salary),
                end = d.end_season
            ),
        };
        let driver = d.clone();
        h_flex()
            .id(SharedString::from(format!("trade-{side:?}-{}", d.staff)))
            .gap(px(10.))
            .px(px(12.))
            .py(px(8.))
            .rounded(px(8.))
            .border_1()
            .border_color(if on { p.accent } else { p.border_variant })
            .bg(p.surface)
            .when(!locked, |d| d.cursor_pointer())
            .opacity(if locked { 0.55 } else { 1. })
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(font_px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .truncate()
                            .child(d.name.clone()),
                    )
                    .child(
                        div()
                            .text_size(font_px(12.))
                            .text_color(p.text_muted)
                            .truncate()
                            .child(line),
                    ),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.draft.toggle(side, &driver) {
                    this.error = None;
                    cx.notify();
                }
            }))
            .into_any_element()
    }

    fn column(
        &self,
        side: Side,
        title: String,
        list: &[TradeDriver],
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let rows: Vec<AnyElement> = list.iter().map(|d| self.driver_row(side, d, p, cx)).collect();
        v_flex()
            .flex_1()
            .min_w_0()
            .gap(px(8.))
            .child(label(title, p))
            .children(rows)
            .when(list.is_empty() && self.busy != Some(Busy::Reading), |d| {
                d.child(
                    div()
                        .text_size(font_px(12.))
                        .text_color(p.text_muted)
                        .child(tr("No drivers to show.")),
                )
            })
    }

    fn flow_button(
        &self,
        text: &'static str,
        flow: Flow,
        id: &'static str,
        cx: &mut Context<Self>,
    ) -> Button {
        let on = self.draft.flow == flow;
        let button = Button::new(id).label(text);
        let button = match on {
            true => button.primary(),
            false => button.ghost(),
        };
        button.on_click(cx.listener(move |this, _, _, cx| {
            this.draft.flow = flow;
            cx.notify();
        }))
    }

    fn trade_card(&self, t: &Trade, answer: bool, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let names = |id: i64| self.name_of(id);
        let id = t.id.clone();
        let (yes, no, gone) = (id.clone(), id.clone(), id.clone());
        let mine = t.from == self.user;
        let who = match mine {
            true => trf!("To {name}", name = t.to_name.clone()),
            false => trf!("From {name}", name = t.from_name.clone()),
        };
        let working = self.busy.is_some();
        let withdraw = !answer && mine && t.status == trade::PROPOSED;
        v_flex()
            .gap(px(8.))
            .p(px(12.))
            .rounded(px(8.))
            .border_1()
            .border_color(p.border_variant)
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .text_size(font_px(12.))
                            .text_color(p.text_muted)
                            .child(who),
                    )
                    .child(Pill::new(status_line(t, &self.user)).tone(tone(t))),
            )
            .child(
                div()
                    .text_size(font_px(13.))
                    .child(describe(t, &self.user, &names)),
            )
            .when(!t.note.is_empty(), |d| {
                d.child(
                    div()
                        .text_size(font_px(12.))
                        .text_color(p.text_muted)
                        .child(t.note.clone()),
                )
            })
            .when(answer, |d| {
                d.child(
                    h_flex()
                        .gap(px(8.))
                        .child(
                            Button::new(SharedString::from(format!("trade-accept-{id}")))
                                .primary()
                                .label(tr("Accept"))
                                .disabled(working)
                                .on_click(
                                    cx.listener(move |this, _, _, cx| this.act(yes.clone(), "accept", cx)),
                                ),
                        )
                        .child(
                            Button::new(SharedString::from(format!("trade-decline-{id}")))
                                .ghost()
                                .label(tr("Decline"))
                                .disabled(working)
                                .on_click(
                                    cx.listener(move |this, _, _, cx| this.act(no.clone(), "decline", cx)),
                                ),
                        ),
                )
            })
            .when(withdraw, |d| {
                d.child(
                    h_flex().child(
                        Button::new(SharedString::from(format!("trade-withdraw-{id}")))
                            .ghost()
                            .label(tr("Withdraw"))
                            .disabled(working)
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.act(gone.clone(), "withdraw", cx)),
                            ),
                    ),
                )
            })
            .into_any_element()
    }

    fn section(
        &self,
        title: String,
        items: &[Trade],
        answer: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if items.is_empty() {
            return None;
        }
        let cards: Vec<AnyElement> = items.iter().map(|t| self.trade_card(t, answer, p, cx)).collect();
        Some(v_flex().gap(px(8.)).child(label(title, p)).children(cards))
    }
}

impl Render for TradeDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let inbox = Inbox::of(&self.user, &self.trades);
        let problem = self.draft.problem();
        let mine = self.drivers.mine.clone();
        let theirs = self.drivers.theirs.clone();
        let propose = Button::new("trade-propose")
            .primary()
            .h(px(38.))
            .px(px(18.))
            .icon(IconName::Send)
            .label(tr("Propose trade"))
            .loading(self.busy == Some(Busy::Proposing))
            .disabled(problem.is_some() || self.busy.is_some())
            .on_click(cx.listener(|this, _, _, cx| this.propose(cx)));
        let pay = self.flow_button(tr("You pay"), Flow::Pay, "trade-pay", cx);
        let receive = self.flow_button(tr("You get"), Flow::Receive, "trade-receive", cx);
        let incoming = self.section(
            trf!("PROPOSED TO YOU \u{00b7} {count}", count = inbox.waiting()),
            &inbox.incoming,
            true,
            p,
            cx,
        );
        let outgoing = self.section(tr("YOUR PROPOSALS").to_owned(), &inbox.outgoing, false, p, cx);
        let history = self.section(tr("RECENT").to_owned(), &inbox.history, false, p, cx);
        let give = self.column(Side::Give, tr("YOU GIVE").to_owned(), &mine, p, cx);
        let get = self.column(
            Side::Get,
            trf!("{name} GIVES", name = self.with_name.to_uppercase()),
            &theirs,
            p,
            cx,
        );
        let hint = problem
            .filter(|_| self.error.is_none() && !self.draft.give.is_empty() && !self.draft.get.is_empty());
        dialog_card(760., p)
            .child(
                h_flex()
                    .gap(px(14.))
                    .items_center()
                    .child(badge(IconName::Users, 44., p))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(font_px(18.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child(trf!("Trade drivers with {name}", name = self.with_name.clone())),
                            )
                            .child(div().text_size(font_px(13.)).text_color(p.text_muted).child(tr(
                                "They accept or decline. The host's game makes the trade at its next sync.",
                            ))),
                    )
                    .child(
                        Button::new("trade-close")
                            .ghost()
                            .icon(IconName::X)
                            .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
                    ),
            )
            .children(incoming)
            .child(h_flex().gap(px(16.)).items_start().child(give).child(get))
            .child(
                v_flex().gap(px(8.)).child(label(tr("CASH"), p)).child(
                    h_flex().gap(px(8.)).child(pay).child(receive).child(
                        div()
                            .flex_1()
                            .child(Input::new(&self.cash).disabled(self.busy.is_some())),
                    ),
                ),
            )
            .when(self.busy == Some(Busy::Reading), |d| {
                d.child(Spinner::new().small())
            })
            .children(self.error.clone().map(Callout::error))
            .children(hint.map(Callout::warning))
            .child(h_flex().child(div().flex_1()).child(propose))
            .children(outgoing)
            .children(history)
    }
}
