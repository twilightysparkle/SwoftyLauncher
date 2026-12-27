use swofty_core::online::modules::newer::Newer;
use swofty_core::online::multiplayer::client::state_of;
use swofty_core::online::multiplayer::types::SessionState;

use super::model::{OwnFix, StepCard, closed_subtitle, room_status};
use super::preview::{FIXTURES, fixture, room};
use super::tracker::{
    Act, Banner, Here, Mark, PlayWord, Tracker, banner, play_word, same_words, saved_copy_line, shows_closed,
    shows_players,
};

/// Everything the room page shows for one state, as the page works it out.
struct Page {
    subtitle: Option<&'static str>,
    banner: Option<Banner>,
    tracker: Tracker,
    play: Option<PlayWord>,
    players: bool,
}

fn page(state: &SessionState, here: Here) -> Page {
    let card = StepCard::of(state, here.leaving).expect("a module with steps");
    let subtitle =
        shows_closed(state, Some(&card)).then(|| closed_subtitle(state.room.is_some(), state.host));
    let st = room_status(state);
    let headline = st
        .problem
        .as_ref()
        .map_or(st.progress.label.clone(), |p| p.text.clone());
    let said = subtitle.unwrap_or("");
    Page {
        subtitle,
        banner: banner(&card, state, here.leaving, &headline, said),
        tracker: Tracker::of(&card, state, &here, said),
        play: play_word(true, here.leaving, Some(state)),
        players: shows_players(state),
    }
}

fn named(name: &str) -> (SessionState, Here) {
    let doc = fixture(name).unwrap_or_else(|| panic!("fixture {name}"));
    let state = state_of(doc).unwrap_or_else(|| panic!("fixture {name} reads"));
    let here = super::preview::room(true, Some(std::ffi::OsStr::new(name)))
        .and_then(|(_, p)| p.here)
        .unwrap_or_default();
    (state, here)
}

fn current(p: &Page) -> Option<&str> {
    p.tracker.nodes.iter().find(|n| n.current).map(|n| n.id.as_str())
}

fn title(p: &Page) -> Option<&str> {
    p.tracker.focus.as_ref().and_then(|f| f.title.as_deref())
}

fn acts(p: &Page) -> Vec<Act> {
    p.tracker
        .focus
        .as_ref()
        .map(|f| f.acts.clone())
        .unwrap_or_default()
}

/// Every text the page shows above and under the row, to check none says what another says.
fn texts(p: &Page) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    all.extend(p.subtitle.map(str::to_owned));
    if let Some(Banner::Over(t)) = &p.banner {
        all.push(t.clone());
    }
    if let Some(f) = &p.tracker.focus {
        all.extend(f.title.clone());
        all.extend(f.lines.iter().cloned());
        all.extend(f.hint.map(str::to_owned));
        if let Some(n) = &f.note {
            all.push(n.text.clone());
            all.extend(n.lines.iter().cloned());
        }
    }
    all
}

#[test]
fn every_fixture_reads_and_previews_by_name() {
    for name in FIXTURES {
        let (state, _) = named(name);
        assert!(!state.steps.is_empty(), "{name}");
        assert!(room(true, Some(std::ffi::OsStr::new(name))).is_some(), "{name}");
        assert!(
            room(false, Some(std::ffi::OsStr::new(name))).is_none(),
            "{name}: a release build"
        );
    }
    assert!(fixture("nope").is_none());
}

/// One row per state the module sends: the step the detail area speaks for, its title, whether a warning or
/// closed text shows, the buttons, and the play button.
#[test]
fn each_state_renders_one_story() {
    struct Row {
        name: &'static str,
        current: Option<&'static str>,
        title: Option<&'static str>,
        warned: bool,
        closed: bool,
        acts: &'static [Act],
        play: Option<PlayWord>,
        players: bool,
    }
    let starting = Some(PlayWord::Busy("Starting…"));
    let table = [
        Row {
            name: "launching",
            current: Some("game"),
            title: Some("Starting F1 25 for the room"),
            warned: false,
            closed: false,
            acts: &[],
            play: starting,
            players: true,
        },
        Row {
            name: "restart-needed",
            current: Some("build"),
            title: Some("F1 25 has to restart for the room"),
            warned: false,
            closed: false,
            acts: &[Act::RestartGame],
            play: starting,
            players: true,
        },
        Row {
            name: "restarting",
            current: Some("build"),
            title: Some("Restarting F1 25 for the room"),
            warned: false,
            closed: false,
            acts: &[],
            play: starting,
            players: true,
        },
        Row {
            name: "lobby",
            current: Some("race"),
            title: Some("Waiting for the race to start"),
            warned: false,
            closed: false,
            acts: &[],
            play: starting,
            players: true,
        },
        Row {
            name: "lobby-host",
            current: Some("race"),
            title: Some("Waiting for the race to start"),
            warned: false,
            closed: false,
            acts: &[],
            play: starting,
            players: true,
        },
        Row {
            name: "racing",
            current: Some("race"),
            title: Some("Racing"),
            warned: false,
            closed: false,
            acts: &[],
            play: starting,
            players: true,
        },
        Row {
            name: "addons-fixable",
            current: Some("build"),
            title: Some("Building the game for the room"),
            warned: true,
            closed: false,
            acts: &[],
            play: starting,
            players: true,
        },
        Row {
            name: "addons-installing",
            current: Some("addons"),
            title: Some("Matching the host's addons"),
            warned: false,
            closed: false,
            acts: &[],
            play: starting,
            players: true,
        },
        Row {
            name: "addons-missing",
            current: Some("addons"),
            title: Some("Add these 2 addons to your Library to join"),
            warned: false,
            closed: false,
            acts: &[Act::OpenLibrary, Act::CheckAgain],
            play: Some(PlayWord::Needed),
            players: true,
        },
        Row {
            name: "game-crashed",
            current: Some("game"),
            title: Some("F1 25 crashed."),
            warned: false,
            closed: false,
            acts: &[Act::Retry],
            play: Some(PlayWord::Needed),
            players: true,
        },
        Row {
            name: "host-closed",
            current: Some("room"),
            title: Some("The host closed the room."),
            warned: false,
            closed: true,
            acts: &[],
            play: None,
            players: false,
        },
        Row {
            name: "relay-lost",
            current: Some("network"),
            title: Some("The connection to the relay dropped."),
            warned: false,
            closed: false,
            acts: &[Act::Retry],
            play: Some(PlayWord::Needed),
            players: true,
        },
        Row {
            name: "finished",
            current: None,
            title: None,
            warned: false,
            closed: true,
            acts: &[],
            play: None,
            players: false,
        },
        Row {
            name: "career-starting",
            current: Some("game"),
            title: Some("Starting F1 25 for the room"),
            warned: false,
            closed: false,
            acts: &[],
            play: starting,
            players: true,
        },
        Row {
            name: "career-setup",
            current: Some("lobby"),
            title: Some("Setting F1 25 up for the career room"),
            warned: false,
            closed: false,
            acts: &[],
            play: starting,
            players: true,
        },
        Row {
            name: "career-host",
            current: Some("lobby"),
            title: Some("Open Two Player Career in F1 25 and create the career"),
            warned: false,
            closed: false,
            acts: &[],
            play: starting,
            players: true,
        },
        Row {
            name: "career-continue",
            current: Some("lobby"),
            title: Some("Open Two Player Career in F1 25 and continue the career"),
            warned: false,
            closed: false,
            acts: &[],
            play: starting,
            players: true,
        },
        Row {
            name: "career-partner-waiting",
            current: Some("build"),
            title: Some("Ana is opening the career"),
            warned: false,
            closed: false,
            acts: &[],
            play: starting,
            players: true,
        },
        Row {
            name: "career-partner-new",
            current: Some("lobby"),
            title: Some("Waiting for Ana to create the career"),
            warned: false,
            closed: false,
            acts: &[],
            play: starting,
            players: true,
        },
        Row {
            name: "career-partner",
            current: Some("lobby"),
            title: Some("Open Two Player Career in F1 25 and join Ana's career"),
            warned: false,
            closed: false,
            acts: &[],
            play: starting,
            players: true,
        },
        Row {
            name: "career-playing",
            current: Some("lobby"),
            title: Some("In Two Player Career"),
            warned: false,
            closed: false,
            acts: &[],
            play: starting,
            players: true,
        },
        Row {
            name: "career-back",
            current: Some("lobby"),
            title: Some("Open Two Player Career in F1 25 and continue the career"),
            warned: false,
            closed: false,
            acts: &[],
            play: starting,
            players: true,
        },
        Row {
            name: "module-outdated",
            current: Some("room"),
            title: Some(
                "This room needs a newer session module; restarting or updating the launcher may help.",
            ),
            warned: false,
            closed: true,
            acts: &[],
            play: None,
            players: false,
        },
        Row {
            name: "join-refused",
            current: Some("room"),
            title: Some("Your Discord account does not have Multiplayer Access."),
            warned: false,
            closed: true,
            acts: &[],
            play: None,
            players: false,
        },
        Row {
            name: "terms-needs",
            current: Some("addons"),
            title: Some("This career needs Pit Wall 1.0.0"),
            warned: false,
            closed: false,
            acts: &[Act::OpenLibrary, Act::CheckAgain],
            play: Some(PlayWord::Needed),
            players: true,
        },
        Row {
            name: "terms-content-missing",
            current: Some("addons"),
            title: Some("Max does not own the F1 2026 content."),
            warned: false,
            closed: false,
            acts: &[Act::Leave],
            play: Some(PlayWord::Needed),
            players: true,
        },
        Row {
            name: "terms-blocked",
            current: Some("lobby"),
            title: Some("Open Two Player Career in F1 25 and continue the career"),
            warned: true,
            closed: false,
            acts: &[],
            play: starting,
            players: true,
        },
        Row {
            name: "terms-addon-refused",
            current: Some("addons"),
            title: Some(
                "Seats 1.0.0 isn't marked for Co-op any more, so this career can't be played with it.",
            ),
            warned: false,
            closed: true,
            acts: &[],
            play: None,
            players: false,
        },
    ];
    assert_eq!(table.len(), FIXTURES.len(), "a row per fixture");
    for row in table {
        let (state, here) = named(row.name);
        let p = page(&state, here);
        let name = row.name;
        assert_eq!(
            current(&p),
            row.current,
            "{name}: the step the detail area speaks for"
        );
        assert_eq!(title(&p), row.title, "{name}: the detail area's title");
        let warned = p.tracker.focus.as_ref().is_some_and(|f| f.note.is_some());
        assert_eq!(warned, row.warned, "{name}: a warning beside the step");
        assert_eq!(p.subtitle.is_some(), row.closed, "{name}: the header says closed");
        assert_eq!(acts(&p), row.acts, "{name}: the buttons");
        assert_eq!(p.play, row.play, "{name}: the play button");
        assert_eq!(p.players, row.players, "{name}: the player list");
        let all = texts(&p);
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                assert!(!same_words(a, b), "{name}: {a:?} is said twice");
            }
        }
    }
}

#[test]
fn a_session_working_normally_shows_no_warning_and_nothing_closed() {
    for name in [
        "launching",
        "restart-needed",
        "restarting",
        "lobby",
        "racing",
        "addons-installing",
    ] {
        let (state, here) = named(name);
        let p = page(&state, here);
        assert!(p.banner.is_none(), "{name}: no line above the row");
        assert!(p.subtitle.is_none(), "{name}: no closed text");
        let focus = p.tracker.focus.as_ref().unwrap();
        assert!(focus.note.is_none(), "{name}: no warning");
        assert!(
            !matches!(focus.mark, Mark::Failed | Mark::Warning),
            "{name}: the step it is on is fine"
        );
        assert!(
            p.tracker
                .nodes
                .iter()
                .all(|n| !matches!(n.mark, Mark::Failed | Mark::Warning)),
            "{name}"
        );
    }
}

/// The detail area of a career room's page: its title and the lines under it.
fn career_story(name: &str) -> (String, Vec<String>) {
    let (state, here) = named(name);
    let focus = page(&state, here).tracker.focus.expect("a step to speak for");
    assert_eq!(focus.mark, Mark::Active, "{name}: a wait stops nothing");
    assert!(focus.acts.is_empty(), "{name}: and has nothing to press");
    assert!(focus.note.is_none(), "{name}");
    (focus.title.unwrap_or_default(), focus.lines)
}

#[test]
fn a_career_rooms_wait_is_its_live_status_with_what_the_session_leaves_out() {
    let lobby = "Wait in the career's lobby until your partner joins.";
    let by_hand = "If F1 25 stays on its main menu, open Career > Two Player Career.";
    let skip = "At \"Add Friend to Game\" choose Skip, then confirm to the end. Your partner joins by themselves once you're in the lobby.";
    let host_skips = "They need to choose Skip at \"Add Friend to Game\" and confirm to the end.";
    let story = |title: &str, lines: &[&str]| {
        (
            title.to_owned(),
            lines.iter().map(|l| (*l).to_owned()).collect::<Vec<String>>(),
        )
    };
    assert_eq!(
        career_story("career-host"),
        story(
            "Open Two Player Career in F1 25 and create the career",
            &[
                "F1 25 opens the new career wizard by itself: create the career there.",
                skip,
                by_hand
            ]
        )
    );
    assert_eq!(
        career_story("career-continue"),
        story(
            "Open Two Player Career in F1 25 and continue the career",
            &[
                "F1 25 opens Two Player Career by itself, with this career selected: press its card.",
                lobby,
                by_hand
            ]
        )
    );
    assert_eq!(
        career_story("career-partner"),
        story(
            "Open Two Player Career in F1 25 and join Ana's career",
            &[
                "F1 25 opens Two Player Career by itself: press the career's card, then make your driver if F1 25 asks.",
                by_hand
            ]
        )
    );
    assert_eq!(
        career_story("career-back"),
        story(
            "Open Two Player Career in F1 25 and continue the career",
            &[
                "Two Player Career is under Career: press the career's card there.",
                lobby
            ]
        ),
        "a game that was in the career opens nothing again"
    );
    assert_eq!(
        career_story("career-partner-new"),
        story(
            "Waiting for Ana to create the career",
            &[host_skips, "F1 25 opens Two Player Career by itself after that."]
        )
    );
    assert_eq!(
        career_story("career-partner-waiting"),
        story(
            "Ana is opening the career",
            &["Your F1 25 starts by itself after that, please stay in the room."]
        ),
        "before the partner's game starts, on the step that starts it"
    );
    let (mut state, here) = named("career-partner-waiting");
    state.room.as_mut().unwrap().career_id = None;
    assert_eq!(
        title(&page(&state, here)),
        Some("Ana is creating the career"),
        "a room with no career yet"
    );
    assert_eq!(
        page(&state, here).tracker.focus.unwrap().lines,
        [
            host_skips,
            "Your F1 25 starts by itself after that, please stay in the room."
        ],
        "with what the host has to press, only for a new career"
    );
    state.host = true;
    assert_eq!(
        title(&page(&state, here)),
        Some("Waiting for Ana to open the lobby"),
        "only the partner waits for the host's career"
    );
    assert_eq!(
        career_story("career-setup"),
        story("Setting F1 25 up for the career room", &[])
    );
    for name in FIXTURES.iter().filter(|n| n.starts_with("career-")) {
        let (state, here) = named(name);
        let p = page(&state, here);
        let all = texts(&p);
        let menu: Vec<&String> = all.iter().filter(|t| t.contains("main menu")).collect();
        assert!(
            menu.iter().all(|t| *t == by_hand),
            "{name}: only the line for a game that stays there speaks of the main menu: {all:?}"
        );
        assert!(
            menu.is_empty() || !here.entered,
            "{name}: never once the game has been in the career, as its main menu leaves the room"
        );
        assert!(!all.join(" | ").contains("LAN"), "{name}: {all:?}");
    }
}

#[test]
fn a_join_the_room_server_turned_away_says_its_sentence_on_the_failed_step() {
    let (mut state, here) = named("join-refused");
    for why in [
        "Your Discord account does not have Multiplayer Access.",
        "This career is already open in another room.",
        "This room continues a career that already has two players.",
        "This room needs a newer session module; restarting or updating the launcher may help.",
    ] {
        let room = state.steps.iter_mut().find(|s| s.id == "room").unwrap();
        room.problem.as_mut().unwrap().text = why.to_owned();
        let p = page(&state, here);
        assert_eq!(p.subtitle, Some("You didn't join the room"));
        let focus = p.tracker.focus.as_ref().unwrap();
        assert_eq!(focus.mark, Mark::Failed, "{why}");
        assert_eq!(
            focus.title.as_deref(),
            Some(why),
            "the room server's own sentence"
        );
        assert_eq!(
            texts(&p).iter().filter(|t| same_words(t, why)).count(),
            1,
            "said once, on the step"
        );
    }
}

#[test]
fn a_career_rooms_page_follows_the_game_out_of_the_career_and_back_in() {
    let lobby = |name: &str| {
        let (state, here) = named(name);
        let p = page(&state, here);
        let node = p.tracker.nodes.iter().find(|n| n.id == "lobby").unwrap();
        assert!(node.current, "{name}: the last step shown speaks for the room");
        assert!(
            acts(&p).is_empty(),
            "{name}: the session follows the game by itself"
        );
        assert_eq!(p.play, Some(PlayWord::Busy("Starting…")), "{name}");
        (node.mark, title(&p).map(str::to_owned))
    };
    let inside = (Mark::Done, Some("In Two Player Career".to_owned()));
    assert_eq!(lobby("career-playing"), inside);
    assert_eq!(
        lobby("career-back"),
        (
            Mark::Active,
            Some("Open Two Player Career in F1 25 and continue the career".to_owned())
        ),
        "back on the game's menus the step is on again, with the session's wait"
    );
}

#[test]
fn a_career_rooms_lobby_step_never_speaks_of_a_lan_lobby() {
    let (mut state, here) = named("career-partner");
    let wait = "joining the host's LAN lobby in the game";
    let step = state.steps.iter_mut().find(|s| s.id == "lobby").unwrap();
    step.detail = Some(wait.to_owned());
    let p = page(&state, here);
    assert_eq!(title(&p), Some("Getting F1 25 ready for the career"));
    assert!(p.tracker.focus.unwrap().lines.is_empty());

    let step = state.steps.iter_mut().find(|s| s.id == "lobby").unwrap();
    step.detail = Some("loading F1 25 into the room's lobby".to_owned());
    let p = page(&state, here);
    assert_eq!(title(&p), Some("Getting F1 25 ready for the career"));
    assert!(p.tracker.focus.unwrap().lines.is_empty());
}

#[test]
fn an_outdated_session_module_is_told_once_where_the_room_stopped() {
    let (state, here) = named("module-outdated");
    let p = page(&state, here);
    let said = "This room needs a newer session module; restarting or updating the launcher may help.";
    assert_eq!(p.subtitle, Some("You didn't join the room"));
    assert!(p.banner.is_none(), "the step says it");
    assert_eq!(title(&p), Some(said));
    let focus = p.tracker.focus.as_ref().unwrap();
    assert_eq!(focus.mark, Mark::Failed);
    assert!(focus.lines.is_empty() && focus.acts.is_empty());
    assert_eq!(texts(&p).iter().filter(|t| same_words(t, said)).count(), 1);
}

#[test]
fn the_room_says_when_its_software_is_the_copy_saved_on_this_pc() {
    let (state, here) = named("restart-needed");
    let line = saved_copy_line();
    let said = |here: Here| {
        texts(&page(&state, here))
            .iter()
            .filter(|t| t.as_str() == line)
            .count()
    };
    assert_eq!(said(here), 0);
    assert_eq!(
        said(Here {
            saved_copy: true,
            ..here
        }),
        1
    );
    assert_eq!(
        said(Here {
            saved_copy: true,
            leaving: true,
            ..here
        }),
        0
    );
}

#[test]
fn the_room_says_who_runs_older_room_software() {
    let (mut state, here) = named("restart-needed");
    let said = |state: &SessionState, here: Here| {
        let texts = texts(&page(state, here));
        texts
            .iter()
            .filter(|t| t.contains("room software"))
            .cloned()
            .collect::<Vec<_>>()
    };
    assert!(said(&state, here).is_empty());
    let other = state.members.iter().position(|m| !m.me).unwrap();
    state.members[other].name = "Max".into();
    state.members[other].connected = true;
    state.members[other].outdated = true;
    assert_eq!(
        said(&state, here),
        ["Older room software: Max. Restarting or updating their launcher after this session may help."]
    );
    state.members[other].connected = false;
    assert!(said(&state, here).is_empty());
    let all_behind = Here {
        own_fix: OwnFix::Restart,
        ..here
    };
    assert_eq!(
        said(&state, all_behind),
        ["Newer room software is out. Restart the launcher after this session to get it."]
    );
    let me = state.members.iter_mut().find(|m| m.me).unwrap();
    (me.connected, me.outdated) = (true, true);
    let with = |own_fix| Here { own_fix, ..here };
    for running in [true, false] {
        let here = Here {
            running,
            ..with(OwnFix::Restart)
        };
        assert_eq!(
            said(&state, here),
            [
                "Your room software is older than another player's. Restart the launcher after this session to update it."
            ]
        );
    }
    assert_eq!(
        said(&state, with(OwnFix::UpdateLauncher)),
        ["Your room software is older than another player's. Update the launcher after this session."]
    );
    assert_eq!(
        said(&state, with(OwnFix::RestartMayHelp)),
        [
            "Your room software is older than another player's. Restarting the launcher after this session may help."
        ]
    );
    assert!(said(&state, with(OwnFix::Nothing)).is_empty());
}

#[test]
fn an_older_module_is_only_blamed_on_what_can_be_updated() {
    for newer in [
        Newer::Unasked,
        Newer::No,
        Newer::Yes,
        Newer::Missed,
        Newer::Unknown,
    ] {
        assert_eq!(OwnFix::of(true, newer), OwnFix::UpdateLauncher);
    }
    assert_eq!(OwnFix::of(false, Newer::Yes), OwnFix::Restart);
    assert_eq!(OwnFix::of(false, Newer::Missed), OwnFix::RestartMayHelp);
    for newer in [Newer::Unasked, Newer::No, Newer::Unknown] {
        assert_eq!(
            OwnFix::of(false, newer),
            OwnFix::Nothing,
            "{newer:?}: no clear answer that it helps"
        );
    }
}

#[test]
fn a_start_for_a_game_the_player_just_closed_is_not_called_a_restart() {
    let (mut state, here) = named("restart-needed");
    let closed = Here {
        running: false,
        ..here
    };
    assert_eq!(
        title(&page(&state, closed)),
        Some("Restarting F1 25 for the room"),
        "an ask to restart, as an older session module sends for it"
    );
    state.launch.as_mut().unwrap().restart = false;
    state.problem = None;
    let build = state.steps.iter_mut().find(|s| s.id == "build").unwrap();
    build.detail = Some("starting F1 25 for the room".to_owned());
    let p = page(&state, closed);
    assert_eq!(title(&p), Some("Getting F1 25 ready for the room"));
    assert!(acts(&p).is_empty(), "nothing runs that would have to close");
    let focus = p.tracker.focus.unwrap();
    assert!(focus.lines.is_empty() && focus.note.is_none());

    let building = Here {
        building: true,
        taken: 2,
        ..closed
    };
    let p = page(&state, building);
    assert_eq!(title(&p), Some("Building the game for the room"));
    assert!(p.tracker.focus.unwrap().lines.is_empty());
    let launching = Here {
        launching: true,
        taken: 2,
        ..closed
    };
    assert_eq!(
        title(&page(&state, launching)),
        Some("Starting F1 25 for the room")
    );
}

#[test]
fn the_restart_says_what_happens_instead_of_the_modules_warning() {
    let (state, here) = named("restart-needed");
    let p = page(&state, here);
    let all = texts(&p).join(" | ");
    assert!(!all.contains("has to restart for this session"), "{all}");
    assert!(
        !all.contains("Restart F1 25 for the room"),
        "the module's wait reads as an order: {all}"
    );
    let focus = p.tracker.focus.unwrap();
    assert_eq!(
        focus.lines,
        ["Restarting closes F1 25, so unsaved progress is lost."]
    );

    let closing = Here {
        closing: true,
        ..here
    };
    let p = page(&state, closing);
    assert_eq!(title(&p), Some("Restarting F1 25 for the room"));
    assert!(acts(&p).is_empty(), "the launcher is already closing it");
    assert_eq!(p.tracker.focus.unwrap().lines, ["Closing F1 25"]);

    let launched = Here {
        running: false,
        launching: true,
        taken: 2,
        ..here
    };
    let p = page(&state, launched);
    assert_eq!(title(&p), Some("Restarting F1 25 for the room"));

    let building = Here {
        running: false,
        building: true,
        taken: 2,
        ..here
    };
    assert_eq!(
        page(&state, building).tracker.focus.unwrap().lines,
        ["Building the game"]
    );
}

#[test]
fn an_ask_the_launcher_took_up_is_not_a_restart_to_press() {
    let (state, here) = named("launching");
    assert!(
        !here.restart_due(&state),
        "taken up: the room's own game is starting"
    );
    let untaken = Here { taken: 0, ..here };
    assert!(
        untaken.restart_due(&state),
        "F1 25 runs and the ask waits for it to close"
    );
    assert!(
        !Here {
            leaving: true,
            ..untaken
        }
        .restart_due(&state)
    );
}

#[test]
fn online_check_failure_offers_logs_instead_of_a_spurious_update() {
    let (mut state, here) = named("game-crashed");
    let game = state.steps.iter_mut().find(|s| s.id == "game").unwrap();
    game.detail = Some("internal diagnostic".into());
    let problem = game.problem.as_mut().unwrap();
    problem.code = "hook_missing_privilege".into();
    problem.text = "Update the launcher.".into();
    problem.retry = Some(false);
    for host in [true, false] {
        state.host = host;
        let p = page(&state, here);
        assert!(title(&p).unwrap().contains("online checks"));
        assert_eq!(acts(&p), vec![Act::SendLogs, Act::Leave]);
        assert!(!texts(&p).join(" ").contains("internal diagnostic"));
        assert!(
            room_status(&state)
                .problem
                .unwrap()
                .text
                .contains("online checks")
        );
    }
}

#[test]
fn a_failed_step_stops_the_row_there_and_offers_what_helps() {
    let (state, here) = named("game-crashed");
    let p = page(&state, here);
    let after: Vec<bool> = p
        .tracker
        .nodes
        .iter()
        .skip_while(|n| n.id != "game")
        .skip(1)
        .map(|n| n.dimmed)
        .collect();
    assert!(!after.is_empty() && after.iter().all(|d| *d));
    let focus = p.tracker.focus.unwrap();
    assert_eq!(focus.mark, Mark::Failed);
    assert!(
        focus
            .lines
            .iter()
            .any(|l| l == "Retry starts F1 25 again for the room.")
    );
    assert!(focus.caption.starts_with("Step 5 of 8"), "{}", focus.caption);
    assert_eq!(
        page(
            &state,
            Here {
                running: true,
                ..here
            }
        )
        .tracker
        .focus
        .unwrap()
        .acts,
        [Act::Retry],
        "no launch ask waits, so nothing to restart"
    );
}

#[test]
fn a_game_closed_while_not_responding_is_named_and_keeps_retry() {
    let (state, here) = named("game-crashed");
    let hung = Here {
        not_responding: true,
        ..here
    };
    let p = page(&state, hung);
    assert_eq!(title(&p), Some("F1 25 was closed while it wasn't responding"));
    assert_eq!(acts(&p), [Act::Retry]);
    let again = Here {
        running: true,
        ..hung
    };
    assert_eq!(
        title(&page(&state, again)),
        Some("F1 25 crashed."),
        "the session that runs now is another game's"
    );
    let mut closed = state.clone();
    let game = closed.steps.iter_mut().find(|s| s.id == "game").unwrap();
    let problem = game.problem.as_mut().unwrap();
    problem.code = "game_exited".into();
    problem.text = "F1 25 closed.".into();
    assert_eq!(title(&page(&closed, hung)), Some("F1 25 closed."));
}

#[test]
fn a_silent_window_shows_only_while_the_game_loads() {
    let said = "F1 25 is still loading. Windows may show it as not responding for a moment. Don't close it.";
    let count = |name: &str, silent: bool, leaving: bool| {
        let (state, here) = named(name);
        let p = page(
            &state,
            Here {
                loading_silent: silent,
                leaving,
                ..here
            },
        );
        texts(&p).iter().filter(|t| t.as_str() == said).count()
    };
    assert_eq!(count("launching", true, false), 1);
    assert_eq!(
        count("launching", false, false),
        0,
        "gone once the window answers"
    );
    assert_eq!(count("launching", true, true), 0);
    assert_eq!(count("racing", true, false), 0);
    assert_eq!(count("game-crashed", true, false), 0);
}

#[test]
fn skipped_steps_get_no_node() {
    let (mut state, here) = named("lobby");
    state.steps[3].state = swofty_core::online::multiplayer::types::StepState::Skipped;
    let p = page(&state, here);
    assert!(p.tracker.nodes.iter().all(|n| n.id != "build"));
    assert_eq!(p.tracker.nodes.len(), 7);
}

#[test]
fn the_closed_room_says_why_once() {
    let (state, here) = named("host-closed");
    let p = page(&state, here);
    assert_eq!(p.subtitle, Some("Room closed"));
    assert!(p.banner.is_none(), "the failed step says why");
    assert!(acts(&p).is_empty(), "Back to rooms in the header is the way on");

    let mut generic = state.clone();
    generic.steps[1].problem.as_mut().unwrap().text = "The room closed.".into();
    let p = page(&generic, here);
    assert_eq!(title(&p), None, "the header already says the room closed");

    let (state, here) = named("finished");
    let p = page(&state, here);
    assert_eq!(p.banner, Some(Banner::Over("The host ended the session".into())));
    assert!(p.tracker.nodes.is_empty());
    let mut plain = state.clone();
    plain.phase = swofty_core::online::multiplayer::types::Phase::Ended("the room closed".into());
    assert_eq!(page(&plain, here).banner, None, "the header says it");
}

#[test]
fn leaving_shows_one_line_and_no_buttons() {
    let (state, here) = named("game-crashed");
    let p = page(
        &state,
        Here {
            leaving: true,
            ..here
        },
    );
    assert_eq!(p.banner, Some(Banner::Leaving));
    assert!(p.tracker.focus.is_none());
    assert!(p.tracker.nodes.iter().all(|n| !n.current));
    assert_eq!(p.play, Some(PlayWord::Busy("Leaving…")));
}

#[test]
fn a_problem_no_step_carries_shows_beside_the_step_not_above_the_row() {
    let (mut state, here) = named("lobby");
    state.problem = Some(swofty_core::online::multiplayer::types::Problem {
        text: "Having trouble reaching the other players.".into(),
        retry: true,
        detail: None,
    });
    let p = page(&state, here);
    assert!(p.banner.is_none());
    let note = p.tracker.focus.unwrap().note.unwrap();
    assert_eq!(note.text, "Having trouble reaching the other players.");
    assert!(note.retry);
}

#[test]
fn the_hint_says_what_to_do_in_the_lobby_and_nothing_stale_while_racing() {
    let (state, here) = named("lobby");
    let p = page(&state, here);
    assert_eq!(
        p.tracker.focus.unwrap().hint,
        Some("The host picks the tracks and starts the race.")
    );
    let (state, here) = named("lobby-host");
    let focus = page(&state, here).tracker.focus.unwrap();
    assert!(focus.race, "the host's race button");
    let (mut state, here) = named("racing");
    assert!(page(&state, here).tracker.focus.unwrap().race);
    state.host = false;
    let focus = page(&state, here).tracker.focus.unwrap();
    assert_eq!(focus.hint, None, "a joiner racing has nothing to do on the page");
    assert!(!focus.race);
}

#[test]
fn the_play_button_follows_the_session_in_neutral_words() {
    let (crashed, _) = named("game-crashed");
    let (lobby, _) = named("lobby");
    let (closed, _) = named("host-closed");
    let table: [(bool, bool, Option<&SessionState>, Option<PlayWord>); 7] = [
        (false, false, None, None),
        (true, false, None, Some(PlayWord::Busy("Starting…"))),
        (true, false, Some(&lobby), Some(PlayWord::Busy("Starting…"))),
        (true, false, Some(&crashed), Some(PlayWord::Needed)),
        (true, true, Some(&crashed), Some(PlayWord::Busy("Leaving…"))),
        (true, false, Some(&closed), None),
        (true, true, Some(&closed), None),
    ];
    for (busy, leaving, state, want) in table {
        assert_eq!(play_word(busy, leaving, state), want, "{busy} {leaving}");
    }
    for word in [
        PlayWord::Busy("Starting…"),
        PlayWord::Busy("Leaving…"),
        PlayWord::Needed,
    ] {
        let label = word.label().to_lowercase();
        for secret in ["room", "lobby", "lan", "multiplayer"] {
            assert!(!label.contains(secret), "{label}");
        }
    }
    let mut legacy = lobby.clone();
    legacy.steps.clear();
    assert_eq!(
        play_word(true, false, Some(&legacy)),
        Some(PlayWord::Busy("Starting…"))
    );
    legacy.problem = Some(swofty_core::online::multiplayer::types::Problem {
        text: "x".into(),
        retry: true,
        detail: None,
    });
    assert_eq!(play_word(true, false, Some(&legacy)), Some(PlayWord::Needed));
}

#[test]
fn the_header_never_says_closed_while_a_step_is_active() {
    let (mut state, here) = named("lobby");
    state.phase = swofty_core::online::multiplayer::types::Phase::Ended("the room closed".into());
    let card = StepCard::of(&state, here.leaving).unwrap();
    assert!(card.rows.is_empty(), "over without a failed step shows no rows");
    assert!(shows_closed(&state, Some(&card)));
    let (live, _) = named("lobby");
    let mut card = StepCard::of(&live, false).unwrap();
    assert!(!shows_closed(&live, Some(&card)));
    let mut over = live.clone();
    over.phase = swofty_core::online::multiplayer::types::Phase::Failed("x".into());
    card.rows.iter_mut().for_each(|r| {
        if r.id == "addons" {
            r.state = swofty_core::online::multiplayer::types::StepState::Active;
        }
    });
    assert!(
        !shows_closed(&over, Some(&card)),
        "an overlay's active step keeps the live header"
    );
}

#[test]
fn same_words_ignores_a_leading_the_case_and_a_full_stop() {
    assert!(same_words("The room closed.", "Room closed"));
    assert!(same_words("room closed", "The Room Closed."));
    assert!(!same_words("The host closed the room.", "Room closed"));
}
