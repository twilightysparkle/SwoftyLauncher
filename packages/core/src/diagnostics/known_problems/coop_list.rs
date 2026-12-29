use super::Diagnosis;
use super::evidence::Evidence;

/// The start of the line the core logs when it closes F1 25 at the session load of a Co-op career whose entrant list
/// this PC does not have (native/src/core/boxes/era/coop_stop.hpp `COOP_STOP`).
pub(super) const COOP_STOPPED: &str = "[era] Co-op career load stopped: ";

/// The same outside a Co-op career, such as a room's Grand Prix (`LIST_STOP`).
pub(super) const LIST_STOPPED: &str = "[era] Entrant list load stopped: ";

/// The id of [`no_entrant_list`]'s diagnosis, whose text the crash dialog translates.
pub const NO_ENTRANT_LIST: &str = "no_entrant_list";

/// A session the core stopped because this PC has no entrant list for it.
pub fn no_entrant_list(e: &Evidence) -> Option<Diagnosis> {
    e.loader.contains(LIST_STOPPED).then(|| Diagnosis {
        id: NO_ENTRANT_LIST,
        title: "This session can't load on this PC".to_owned(),
        what: "F1 25 can't find this session's list of cars on this PC. It was closed before the session started, \
               because it would have crashed."
            .to_owned(),
        steps: vec![
            "In a multiplayer room, ask the host to close F1 25 and start it again from the room, then start \
             yours again from the room."
                .to_owned(),
            "If that doesn't help, press Send Logs and say what you were loading.".to_owned(),
        ],
    })
}

/// The id of [`no_coop_list`]'s diagnosis, whose text the crash dialog translates.
pub const NO_COOP_LIST: &str = "coop_no_list";

/// A Co-op career the core stopped because this PC has no entrant list for it.
pub fn no_coop_list(e: &Evidence) -> Option<Diagnosis> {
    e.loader.contains(COOP_STOPPED).then(|| Diagnosis {
        id: NO_COOP_LIST,
        title: "This Co-op career can't load on this PC".to_owned(),
        what: "F1 25 can't find this career's list of cars on this PC. It was closed before the session started, \
               because it would have crashed."
            .to_owned(),
        steps: vec![
            "If you were hosting, ask the other player to host this career instead.".to_owned(),
            "If the other player was hosting, or that doesn't help, press Send Logs and say which career it is."
                .to_owned(),
        ],
    })
}
