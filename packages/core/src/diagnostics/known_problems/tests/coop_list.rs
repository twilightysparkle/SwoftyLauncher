use super::super::coop_list::{COOP_STOPPED, NO_COOP_LIST, no_coop_list};
use super::*;

const STOPPED: &str = "\
2026-12-26 14:24:35.308 [30384] [era] Co-op career load stopped: this PC does not have the career's list of cars. F1 25 closes now instead of crashing on it
";

#[test]
fn a_coop_career_without_its_list_says_so() {
    let d = no_coop_list(&ev(STOPPED, &[])).expect("the stopped load is recognised");
    assert_eq!(d.id, NO_COOP_LIST);
    assert!(
        d.what.contains("can't find this career's list of cars"),
        "{}",
        d.what
    );
    assert!(d.steps[0].contains("If you were hosting"), "{:?}", d.steps);
    assert!(d.steps[1].contains("Send Logs"), "{:?}", d.steps);
    assert!(log_needles().contains(&COOP_STOPPED));
}

#[test]
fn other_stops_are_not_a_missing_coop_list() {
    for log in [
        "2026-12-26 14:24:25.912 [20436] [era] Driver Career load stopped: the game left the entrants manager's list empty\n",
        "2026-12-26 14:24:25.912 [20436] [era] co-op list guard armed: a Co-op career whose list of cars is not on this PC stops with a message instead of faulting in the garage step\n",
        "",
    ] {
        assert!(no_coop_list(&ev(log, &[])).is_none(), "{log}");
    }
}
