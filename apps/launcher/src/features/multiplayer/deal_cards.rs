//! The manager deals of an F1 Manager 2024 room, as the Deals tool of the MANAGER TOOLS card: the deals the host's book
//! holds for this player, each with the answers the player can give (accept, counter, decline or withdraw). The host's
//! book is read through the module (`deals.book`) and the answers go back through it (`deals.send`), so the host's
//! engine checks each one. A counter keeps the deal's object (the driver, the design, the season's supplier) and
//! changes its money and dates through the form for its kind.
//!
//! The rules the tool follows are in [`cards`], [`actions`], [`fields`] and [`step`], which the tests cover.

use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::{Disableable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use serde_json::{Value, json};
use swofty_core::games::f1_manager_24::multiplayer::{self as mp, LivePage, Room};
use swofty_i18n::tr;

use super::manager_tools::ManagerTool;
use super::model::module_why;
use crate::shell::Shell;
use crate::shell::notices::{Notification, post};
use crate::ui::scale::{Hit, font_px, line_px, px};
use crate::ui::theme::Palette;

const DEALS_EVERY: Duration = Duration::from_secs(15);

/// The Deals tool: its body renders the deal cards, and the state lives here (the tool's body gets the shell read-only).
pub(crate) struct DealsTool;

impl ManagerTool for DealsTool {
    fn key(&self) -> &'static str {
        "deals"
    }
    fn label(&self) -> &'static str {
        tr("Deals")
    }
    fn icon(&self) -> IconName {
        IconName::Handshake
    }
    fn closed_because(&self, room: &Room, _: Option<&LivePage>) -> Option<&'static str> {
        room.career
            .is_none()
            .then(|| tr("Deals open once the host has shared the career."))
    }
    fn body(
        &self,
        shell: &Shell,
        room: &Room,
        _: Option<&LivePage>,
        p: Palette,
        cx: &mut Context<Shell>,
    ) -> AnyElement {
        poll(shell, cx);
        render(room, p, cx)
    }
}

#[derive(Default)]
struct State {
    rows: Vec<Value>,
    read: Option<Instant>,
    reading: bool,
    sending: bool,
    counter: Option<(u64, Value)>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    let mut guard: MutexGuard<'_, Option<State>> = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(guard.get_or_insert_with(State::default))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Card {
    pub id: u64,
    pub kind: String,
    pub from: String,
    pub to: String,
    pub by: String,
    pub status: String,
    pub note: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Act {
    Accept,
    Counter,
    Decline,
}

/// The deals the book holds for the player, in the order the book sends them.
pub(crate) fn cards(rows: &[Value]) -> Vec<Card> {
    rows.iter()
        .filter_map(|row| {
            Some(Card {
                id: row.get("id")?.as_u64()?,
                kind: row.get("kind")?.as_str()?.to_owned(),
                from: row.get("from")?.as_str()?.to_owned(),
                to: row.get("to")?.as_str()?.to_owned(),
                by: row.get("by")?.as_str()?.to_owned(),
                status: row.get("status")?.as_str()?.to_owned(),
                note: row
                    .get("note")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
            })
        })
        .collect()
}

/// The answers `me` can give to `card`: the other side accepts, counters or declines an open offer, and the proposer
/// withdraws it (a decline). A ready deal waits for the day step, and a closed deal has no answers.
pub(crate) fn actions(card: &Card, me: &str) -> Vec<Act> {
    let open = card.status == "offered";
    let party = card.from == me || card.to == me;
    match (open, party, card.by == me) {
        (true, true, true) => vec![Act::Decline],
        (true, true, false) => vec![Act::Accept, Act::Counter, Act::Decline],
        _ => Vec::new(),
    }
}

/// The topic that sends `act` to the host (a counter carries its terms, the others only the deal's id).
pub(crate) fn topic(act: Act) -> &'static str {
    match act {
        Act::Accept => "deals.accept",
        Act::Counter => "deals.counter",
        Act::Decline => "deals.decline",
    }
}

/// The topic body for `act` on deal `id`.
pub(crate) fn body(id: u64) -> Value {
    json!({ "id": id })
}

/// One number a counter changes: its key in the deal's terms, and the step and limits of the form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Field {
    pub key: &'static str,
    pub step: i64,
    pub min: i64,
    pub max: i64,
}

impl Field {
    pub(crate) fn label(&self) -> &'static str {
        match self.key {
            "weeks" => tr("Weeks"),
            "wage_share" => tr("Wage share %"),
            "fee" => tr("Fee"),
            "cash" => tr("Cash"),
            "salary" => tr("Salary"),
            "season" => tr("Season"),
            "fee_per_race" => tr("Fee per race"),
            other => other,
        }
    }
}

const MONEY_MAX: i64 = 10_000_000_000;
const SEASON: (i64, i64) = (1950, 2200);

/// The form of a counter for a deal of `kind`: the money and dates it can change (the object of the deal stays).
pub(crate) fn fields(kind: &str) -> &'static [Field] {
    const WEEKS: Field = Field {
        key: "weeks",
        step: 1,
        min: 1,
        max: 60,
    };
    const SHARE: Field = Field {
        key: "wage_share",
        step: 10,
        min: 0,
        max: 100,
    };
    const FEE: Field = Field {
        key: "fee",
        step: 100_000,
        min: 0,
        max: MONEY_MAX,
    };
    const CASH: Field = Field {
        key: "cash",
        step: 100_000,
        min: -MONEY_MAX,
        max: MONEY_MAX,
    };
    const SALARY: Field = Field {
        key: "salary",
        step: 100_000,
        min: 0,
        max: MONEY_MAX,
    };
    const SEASON_FIELD: Field = Field {
        key: "season",
        step: 1,
        min: SEASON.0,
        max: SEASON.1,
    };
    const PER_RACE: Field = Field {
        key: "fee_per_race",
        step: 100_000,
        min: 0,
        max: MONEY_MAX,
    };
    match kind {
        "loan" => &[WEEKS, SHARE, FEE],
        "reserve_loan" | "design" => &[FEE],
        "swap" => &[CASH],
        "engine_supply" => &[SEASON_FIELD, PER_RACE],
        "hire" => &[SALARY],
        _ => &[],
    }
}

/// `terms` with the field moved one step (`delta` steps), held inside the field's limits.
pub(crate) fn step(terms: &mut Value, field: &Field, delta: i64) {
    let current = terms.get(field.key).and_then(Value::as_i64).unwrap_or(field.min);
    let next = current
        .saturating_add(delta.saturating_mul(field.step))
        .clamp(field.min, field.max);
    terms[field.key] = json!(next);
}

/// A deal's terms without its kind tag: the terms a counter sends.
pub(crate) fn counter_terms(row: &Value) -> Value {
    let mut terms = row.get("terms").cloned().unwrap_or_else(|| json!({}));
    if let Value::Object(map) = &mut terms {
        map.remove("kind");
    }
    terms
}

/// The kind of deal as the card names it.
pub(crate) fn kind_label(kind: &str) -> String {
    match kind {
        "loan" => tr("Driver loan").to_owned(),
        "reserve_loan" => tr("Reserve loan").to_owned(),
        "swap" => tr("Driver swap").to_owned(),
        "design" => tr("Design copy").to_owned(),
        "engine_supply" => tr("Engine supply").to_owned(),
        "hire" => tr("Hire").to_owned(),
        other => other.to_owned(),
    }
}

/// What the card says about the deal's state.
pub(crate) fn status_label(status: &str) -> String {
    match status {
        "offered" => tr("Waiting for an answer").to_owned(),
        "ready" => tr("Agreed, applies at the next day").to_owned(),
        "applied" => tr("Applied").to_owned(),
        "declined" => tr("Declined").to_owned(),
        "expired" => tr("Expired").to_owned(),
        "refused" => tr("Refused by the career's rules").to_owned(),
        "ended" => tr("Ended").to_owned(),
        other => other.to_owned(),
    }
}

/// Reads the room's deals for the player when the last read is old, in the background.
fn poll(shell: &Shell, cx: &mut Context<Shell>) {
    let Ok(ask) = shell.manager_ask() else {
        return;
    };
    let go = state(|s| {
        if s.reading || s.sending || s.read.is_some_and(|at| at.elapsed() < DEALS_EVERY) {
            return false;
        }
        s.reading = true;
        s.read = Some(Instant::now());
        true
    });
    if !go {
        return;
    }
    cx.spawn(async move |this, cx| {
        let got = cx
            .background_executor()
            .spawn(async move {
                let client = mp::load(&ask.root, &ask.token).map_err(|e| module_why(&e))?;
                client.deals(&ask.user)
            })
            .await;
        state(|s| {
            s.reading = false;
            if let Ok(rows) = got {
                s.rows = rows;
            }
        });
        this.update(cx, |_, cx| cx.notify()).ok();
    })
    .detach();
}

/// Sends a deal topic to the host and then reads the book again.
fn send(shell: &mut Shell, topic: &'static str, body: Value, cx: &mut Context<Shell>) {
    let Ok(ask) = shell.manager_ask() else {
        return;
    };
    state(|s| s.sending = true);
    cx.spawn(async move |this, cx| {
        let sent = cx
            .background_executor()
            .spawn(async move {
                let client = mp::load(&ask.root, &ask.token).map_err(|e| module_why(&e))?;
                client.deal_send(topic, body)
            })
            .await;
        state(|s| {
            s.sending = false;
            s.read = None;
            if sent.is_ok() {
                s.counter = None;
            }
        });
        this.update(cx, |_, cx| {
            if let Err(why) = sent {
                post(Notification::info(why), cx);
            }
            cx.notify();
        })
        .ok();
    })
    .detach();
}

fn render(room: &Room, p: Palette, cx: &mut Context<Shell>) -> AnyElement {
    let (rows, counter, sending) = state(|s| (s.rows.clone(), s.counter.clone(), s.sending));
    let deals = cards(&rows);
    if deals.is_empty() {
        return div()
            .text_size(font_px(12.))
            .line_height(line_px(17.))
            .text_color(p.text_muted)
            .child(tr("Deals with other managers show here once you make one."))
            .into_any_element();
    }
    let me = room.user.clone();
    v_flex()
        .gap(px(12.))
        .children(deals.into_iter().map(|c| {
            let answers = actions(&c, &me);
            let line = format!("{} \u{00b7} {}", kind_label(&c.kind), status_label(&c.status));
            let id = c.id;
            let mut block = v_flex()
                .gap(px(6.))
                .child(
                    div()
                        .text_size(font_px(13.))
                        .text_color(p.text)
                        .font_weight(FontWeight::MEDIUM)
                        .child(line),
                )
                .when(!c.note.is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(font_px(12.))
                            .text_color(p.text_muted)
                            .child(c.note.clone()),
                    )
                });
            let countering = counter
                .as_ref()
                .filter(|(cid, _)| *cid == id)
                .map(|(_, t)| t.clone());
            match countering {
                Some(terms) => block = block.child(counter_form(id, &c.kind, terms, sending, p, cx)),
                None => {
                    block = block.child(h_flex().gap(px(8.)).children(answers.into_iter().map(|act| {
                        let label = match act {
                            Act::Accept => tr("Accept"),
                            Act::Counter => tr("Counter"),
                            Act::Decline if c.by == me => tr("Withdraw"),
                            Act::Decline => tr("Decline"),
                        };
                        let tag = match act {
                            Act::Accept => 0,
                            Act::Counter => 1,
                            Act::Decline => 2,
                        };
                        Button::new(SharedString::from(format!("f1m-deal-{id}-{tag}")))
                            .outline()
                            .tap_sm()
                            .label(label)
                            .disabled(sending)
                            .on_click(cx.listener(move |this, _, _, cx| match act {
                                Act::Counter => {
                                    let terms = rows_terms(id);
                                    state(|s| s.counter = Some((id, terms)));
                                    cx.notify();
                                }
                                Act::Accept => send(this, topic(act), body(id), cx),
                                Act::Decline => send(this, topic(act), body(id), cx),
                            }))
                    })));
                }
            }
            block
        }))
        .into_any_element()
}

/// The terms of the deal `id` in the last read, without the kind, for the counter form to start from.
fn rows_terms(id: u64) -> Value {
    state(|s| {
        s.rows
            .iter()
            .find(|r| r.get("id").and_then(Value::as_u64) == Some(id))
            .map(counter_terms)
            .unwrap_or_else(|| json!({}))
    })
}

/// The counter form for deal `id`: one row per number of the kind, with steps, and Send or Cancel.
fn counter_form(
    id: u64,
    kind: &str,
    terms: Value,
    sending: bool,
    p: Palette,
    cx: &mut Context<Shell>,
) -> Div {
    let mut form = v_flex()
        .gap(px(6.))
        .child(div().text_size(font_px(12.)).text_color(p.text_muted).child(tr(
            "Your counter keeps the deal's object and changes these terms.",
        )));
    for (i, field) in fields(kind).iter().enumerate() {
        let value = terms.get(field.key).and_then(Value::as_i64).unwrap_or(field.min);
        form = form.child(
            h_flex()
                .gap(px(8.))
                .items_center()
                .child(
                    div()
                        .flex_1()
                        .text_size(font_px(12.))
                        .text_color(p.text)
                        .child(field.label()),
                )
                .child(
                    Button::new(SharedString::from(format!("f1m-deal-{id}-f{i}-dn")))
                        .outline()
                        .tap_sm()
                        .label("-")
                        .disabled(sending)
                        .on_click(cx.listener(move |_, _, _, cx| {
                            state(|s| {
                                if let Some((cid, t)) = s.counter.as_mut()
                                    && *cid == id
                                {
                                    step(t, field, -1);
                                }
                            });
                            cx.notify();
                        })),
                )
                .child(
                    div()
                        .min_w(px(90.))
                        .text_size(font_px(12.))
                        .child(value.to_string()),
                )
                .child(
                    Button::new(SharedString::from(format!("f1m-deal-{id}-f{i}-up")))
                        .outline()
                        .tap_sm()
                        .label("+")
                        .disabled(sending)
                        .on_click(cx.listener(move |_, _, _, cx| {
                            state(|s| {
                                if let Some((cid, t)) = s.counter.as_mut()
                                    && *cid == id
                                {
                                    step(t, field, 1);
                                }
                            });
                            cx.notify();
                        })),
                ),
        );
    }
    form.child(
        h_flex()
            .gap(px(8.))
            .child(
                Button::new(SharedString::from(format!("f1m-deal-{id}-send")))
                    .outline()
                    .tap_sm()
                    .label(tr("Send counter"))
                    .disabled(sending)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let terms = state(|s| s.counter.as_ref().map(|(_, t)| t.clone()));
                        if let Some(terms) = terms {
                            send(this, topic(Act::Counter), json!({ "id": id, "terms": terms }), cx);
                        }
                    })),
            )
            .child(
                Button::new(SharedString::from(format!("f1m-deal-{id}-cancel")))
                    .outline()
                    .tap_sm()
                    .label(tr("Cancel"))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        state(|s| s.counter = None);
                        cx.notify();
                    })),
            ),
    )
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::{Act, Field, actions, body, cards, counter_terms, fields, step, topic};

    fn row(id: u64, status: &str, by: &str) -> Value {
        let mut m = serde_json::Map::new();
        m.insert("id".into(), Value::from(id));
        m.insert("kind".into(), Value::from("loan"));
        m.insert("from".into(), Value::from("a"));
        m.insert("to".into(), Value::from("b"));
        m.insert("by".into(), Value::from(by));
        m.insert("status".into(), Value::from(status));
        m.insert("note".into(), Value::from(""));
        Value::Object(m)
    }

    #[test]
    fn the_other_side_accepts_counters_or_declines_an_open_offer() {
        let c = &cards(&[row(1, "offered", "a")])[0];
        assert_eq!(actions(c, "b"), vec![Act::Accept, Act::Counter, Act::Decline]);
        assert_eq!(actions(c, "a"), vec![Act::Decline]);
        assert!(actions(c, "z").is_empty());
    }

    #[test]
    fn a_closed_or_ready_deal_has_no_answers() {
        let closed = ["ready", "applied", "declined", "expired", "refused", "ended"];
        for status in closed {
            let c = &cards(&[row(1, status, "a")])[0];
            assert!(actions(c, "b").is_empty());
        }
    }

    #[test]
    fn answers_go_to_the_topic_the_host_checks() {
        assert_eq!(topic(Act::Accept), "deals.accept");
        assert_eq!(topic(Act::Counter), "deals.counter");
        assert_eq!(topic(Act::Decline), "deals.decline");
        assert_eq!(body(7)["id"], 7);
    }

    #[test]
    fn rows_missing_their_parties_are_left_out() {
        assert!(cards(&[Value::from(1)]).is_empty());
    }

    #[test]
    fn every_kind_has_its_form_and_loans_keep_their_terms_under_a_counter() {
        for kind in ["loan", "reserve_loan", "swap", "design", "engine_supply", "hire"] {
            assert!(!fields(kind).is_empty(), "{kind}");
        }
        assert!(fields("unknown").is_empty());
        let row = serde_json::json!({
            "id": 3, "kind": "loan", "terms": { "kind": "loan", "staff": 101, "weeks": 2, "wage_share": 40, "fee": 0 }
        });
        let terms = counter_terms(&row);
        assert_eq!(terms.get("kind"), None);
        assert_eq!(terms["staff"], 101, "the driver stays");
    }

    #[test]
    fn steps_move_inside_the_limits() {
        let weeks = Field {
            key: "weeks",
            step: 1,
            min: 1,
            max: 60,
        };
        let mut t = serde_json::json!({ "weeks": 60, "staff": 101 });
        step(&mut t, &weeks, 1);
        assert_eq!(t["weeks"], 60);
        step(&mut t, &weeks, -100);
        assert_eq!(t["weeks"], 1);
        assert_eq!(t["staff"], 101);
        let mut empty = serde_json::json!({});
        step(&mut empty, &weeks, 2);
        assert_eq!(empty["weeks"], 3, "a missing number starts at its minimum");
    }
}
