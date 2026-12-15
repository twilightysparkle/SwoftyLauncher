use swofty_core::games::f1_manager_24::multiplayer::{Member, Trade, TradeDriver, trade};

use super::manager_trade::{Block, blocked};
use super::trade_dialog::{
    CASH_MAX, Draft, Flow, HISTORY_SHOWN, Inbox, SIDE_MAX, Side, describe, money, status_line,
};

fn driver(staff: i64, locked: Option<&str>) -> TradeDriver {
    TradeDriver {
        staff,
        name: ["Driver ", &staff.to_string()].concat(),
        locked: locked.map(str::to_owned),
        ..TradeDriver::default()
    }
}

fn offer(id: &str, from: &str, to: &str, status: &str, at: i64) -> Trade {
    Trade {
        id: id.into(),
        from: from.into(),
        to: to.into(),
        give: vec![1],
        get: vec![2],
        status: status.into(),
        updated_at: at,
        ..Trade::default()
    }
}

#[test]
fn a_driver_is_picked_and_dropped_and_a_locked_one_stays_out() {
    let mut d = Draft::default();
    assert!(d.toggle(Side::Give, &driver(1, None)));
    assert!(d.picked(Side::Give, 1));
    assert!(!d.picked(Side::Get, 1));
    assert!(d.toggle(Side::Give, &driver(1, None)));
    assert!(!d.picked(Side::Give, 1));
    assert!(!d.toggle(Side::Get, &driver(2, Some("in a contract negotiation"))));
    assert!(d.get.is_empty());
}

#[test]
fn a_side_holds_three_drivers() {
    let mut d = Draft::default();
    for staff in 1..=SIDE_MAX as i64 {
        assert!(d.toggle(Side::Give, &driver(staff, None)));
    }
    assert!(!d.toggle(Side::Give, &driver(9, None)));
    assert_eq!(d.give.len(), SIDE_MAX);
    assert!(
        d.toggle(Side::Give, &driver(1, None)),
        "a picked one can still be dropped"
    );
    assert!(d.toggle(Side::Give, &driver(9, None)));
}

#[test]
fn cash_is_whole_dollars_signed_by_who_pays() {
    let mut d = Draft::default();
    assert_eq!(d.cash_amount(), Ok(0));
    d.cash = "$1,500,000".into();
    assert_eq!(d.cash_amount(), Ok(1_500_000));
    d.flow = Flow::Receive;
    assert_eq!(d.cash_amount(), Ok(-1_500_000));
    d.cash = "12.5".into();
    assert!(d.cash_amount().is_err());
    d.cash = "-5".into();
    assert!(d.cash_amount().is_err());
    d.cash = (CASH_MAX + 1).to_string();
    assert!(d.cash_amount().is_err());
    d.cash = CASH_MAX.to_string();
    assert_eq!(d.cash_amount(), Ok(-CASH_MAX));
}

#[test]
fn a_trade_needs_a_driver_on_each_side_and_a_good_amount() {
    let mut d = Draft::default();
    assert!(d.problem().is_some());
    d.toggle(Side::Give, &driver(1, None));
    assert!(d.problem().is_some());
    d.toggle(Side::Get, &driver(2, None));
    assert_eq!(d.problem(), None);
    d.cash = "lots".into();
    assert!(d.problem().is_some());
}

#[test]
fn the_inbox_sorts_what_is_for_the_player_what_they_sent_and_what_is_over() {
    let trades = vec![
        offer("1", "other", "me", trade::PROPOSED, 10),
        offer("2", "me", "other", trade::PROPOSED, 11),
        offer("3", "me", "other", trade::DECLINED, 12),
        offer("4", "other", "me", trade::APPLIED, 14),
        offer("5", "x", "y", trade::PROPOSED, 15),
    ];
    let inbox = Inbox::of("me", &trades);
    assert_eq!(
        inbox.incoming.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
        ["1"]
    );
    assert_eq!(
        inbox.outgoing.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
        ["2"]
    );
    assert_eq!(
        inbox.history.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
        ["4", "3"]
    );
    assert_eq!(inbox.waiting(), 1);
}

#[test]
fn the_inbox_keeps_the_newest_few_finished_trades() {
    let trades: Vec<Trade> = (0..HISTORY_SHOWN as i64 + 3)
        .map(|i| offer(&i.to_string(), "me", "other", trade::EXPIRED, i))
        .collect();
    let inbox = Inbox::of("me", &trades);
    assert_eq!(inbox.history.len(), HISTORY_SHOWN);
    assert_eq!(inbox.history[0].id, (HISTORY_SHOWN + 2).to_string());
}

#[test]
fn a_trade_reads_from_each_players_side() {
    let names = |id: i64| ["Driver ", &id.to_string()].concat();
    let mut t = offer("1", "me", "other", trade::PROPOSED, 1);
    t.cash = 1_500_000;
    assert_eq!(
        describe(&t, "me", &names),
        "You give Driver 1 for Driver 2, and you pay $1,500,000"
    );
    assert_eq!(
        describe(&t, "other", &names),
        "You give Driver 2 for Driver 1, and you get $1,500,000"
    );
    t.cash = 0;
    assert_eq!(describe(&t, "other", &names), "You give Driver 2 for Driver 1");
}

#[test]
fn money_has_thousands_separators() {
    assert_eq!(money(0), "$0");
    assert_eq!(money(999), "$999");
    assert_eq!(money(1_000), "$1,000");
    assert_eq!(money(1_234_567), "$1,234,567");
    assert_eq!(money(-2_500), "-$2,500");
}

#[test]
fn a_finished_trade_says_what_the_host_did() {
    let mut t = offer("1", "me", "other", trade::REFUSED, 1);
    t.text = "Hamilton is in a contract negotiation".into();
    assert_eq!(status_line(&t, "me"), "Hamilton is in a contract negotiation.");
    t.text.clear();
    assert!(status_line(&t, "me").contains("wouldn't allow"));
    t.status = trade::APPLIED.into();
    assert_eq!(status_line(&t, "me"), "Done");
}

#[test]
fn each_side_reads_a_status_as_its_own() {
    let mut t = offer("1", "me", "other", trade::PROPOSED, 1);
    assert_eq!(status_line(&t, "me"), "Waiting for an answer");
    assert_eq!(status_line(&t, "other"), "Waiting for your answer");
    t.status = trade::DECLINED.into();
    assert_eq!(status_line(&t, "me"), "Declined");
    assert_eq!(status_line(&t, "other"), "You declined");
    t.status = trade::WITHDRAWN.into();
    assert_eq!(status_line(&t, "me"), "You withdrew it");
    assert_eq!(status_line(&t, "other"), "Withdrawn");
    t.status = trade::ACCEPTED.into();
    assert_eq!(status_line(&t, "me"), status_line(&t, "other"));
    t.status = trade::EXPIRED.into();
    assert_eq!(status_line(&t, "me"), status_line(&t, "other"));
}

#[test]
fn a_member_can_be_traded_with_once_they_have_a_team_and_nothing_else_stops_it() {
    let synced = Member {
        team: Some(3),
        ..Member::default()
    };
    let fresh = Member::default();
    assert_eq!(blocked(&synced, true), None);
    assert_eq!(blocked(&fresh, true), Some(Block::NoTeam));
    assert_eq!(blocked(&synced, false), Some(Block::NoCareer));
    assert_eq!(blocked(&fresh, false), Some(Block::NoCareer));
}
