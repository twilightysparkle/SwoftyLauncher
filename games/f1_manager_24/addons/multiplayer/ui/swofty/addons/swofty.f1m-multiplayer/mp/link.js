// Everything that goes wrong or takes time in the room. A problem shows only after it has lasted (show), and leaves only
// after it has been gone for a while (hide), so a connection that comes and goes never flickers. Most stay one line at the
// top of the screen; one that stops the player opens the game's own dialog, once, and goes on as the line.
define(["./kit", "./motion", "./place"], function (Kit, Motion, Place) {
    "use strict";

    // Off until the game's dialog was seen whole with its button: it takes all input while it is open. Off, nothing here
    // takes input, and the line adds what the player can do once the dialog would have opened.
    var OPTIONS = { dialog: false };
    var DIALOG = "project/modules/dialogsModule/components/HorizontalDialogBox";
    var DIALOG_TYPES = "project/modules/dialogsModule/data/DialogTypes";
    var LAYERS = "project/utils/VoltaLayerPriority";
    var DROPS = 3;
    var DROPS_MS = 180000;
    var WEAK_CALM_MS = 60000;
    var PING_WEAK = 300;
    // Taking a career keeps the game and the line busy, and the ping is an average that falls slowly after it.
    var LOADED_MS = 20000;
    var PING_FINE = 200;
    var BACK_MS = 2500;
    var AGAIN_MS = 300000;
    var SLOW_MS = 90000;
    var STUCK_MS = 240000;
    var LEAVE_MS = 200;
    var CLOSE_MS = 900;
    var LOGGED = 20;
    var NAME_FITS = 11;
    // What "Waiting for " leaves of the 32 characters of a line.
    var WAITED_FITS = 20;
    var READ_MS = 6000;
    var LATER_MS = 180000;
    var BAND_MS = 600;
    // What the band of the race weekend (module waiting) explains itself: no line about these while it does.
    var BAND_SAYS = ["host_left", "own_weekend", "no_live", "paused", "join", "behind", "day_taken"];

    // What stops the room for this player. The other lines can wait.
    var TROUBLE = ["closed", "launcher", "lost", "launch", "blocked", "host_left", "room_gone", "core", "quiet"];

    // once: shown for this long, then not again in this view.
    // rank: the lowest one is on screen. show, hide: how long it must last, and be gone. screen: when it takes the screen.
    var RULES = {
        closed: { rank: 1, show: 400, hide: 3000, screen: 400 },
        launcher: { rank: 2, show: 6000, hide: 1500, screen: 15000, back: "launcher" },
        lost: { rank: 3, show: 2500, hide: 1500, screen: 30000, back: "room" },
        launch: { rank: 4, show: 500, hide: 1500, screen: 500 },
        addons: { rank: 5, show: 1500, hide: 1500, screen: 1500 },
        blocked: { rank: 6, show: 3000, hide: 2000, screen: 3000 },
        host_left: { rank: 7, show: 4000, hide: 1500, screen: 25000, back: "host" },
        own_weekend: { rank: 8, show: 1500, hide: 1500, screen: 6000 },
        no_live: { rank: 9, show: 2000, hide: 2000, screen: 4000 },
        paused: { rank: 10, show: 4000, hide: 1500, screen: 25000 },
        join: { rank: 11, show: 1000, hide: 1200, screen: 20000, back: "joined" },
        behind: { rank: 12, show: 1500, hide: 1500 },
        core: { rank: 13, show: 10000, hide: 1500 },
        room_gone: { rank: 14, show: 1500, hide: 1500 },
        quiet: { rank: 15, show: 3000, hide: 1000 },
        day_taken: { rank: 16, show: 1500, hide: 1500 },
        others: { rank: 18, show: 2000, hide: 1500, once: 15000 },
        weak: { rank: 17, show: 1500, hide: 3000 }
    };

    var CAPABILITY = {
        "career.live": "share the career",
        "career.humans": "give each team to its player",
        "career.flow": "wait for the other players",
        "race.read": "read the race",
        "race.control": "take the players' orders",
        "race.puppet": "show the host's race"
    };

    // The first match wins, so the special ones come before the wide ones.
    var CAUSES = [
        ["removed", /removed you|\bkicked\b|\bbanned\b/i],
        ["replaced", /somewhere else|another (pc|computer|launcher) (joined|connected)/i],
        ["away_too_long", /dropped you|while your launcher was away/i],
        ["sign_in", /sign(ed)? in|\bsession expired|unauthori[sz]ed|HTTP 401/i],
        ["no_access", /doesn't? (offer|have).*(multiplayer|access)|does not have .*access|not_allowed|isn't cleared/i],
        ["launcher_old", /update (the|your|swofty) ?launcher|newer launcher|needs? .*newer version of the launcher|no Swofty Std native files|std-native core isn't installed|this Swofty Std can't/i],
        ["room_closed", /room (is |has )?(closed|gone|over)|host closed|no such (room|lobby)|host_gone|host_left/i],
        ["launcher_gone", /launcher isn't answering|launcher answered \d|asking the launcher|career bridge is not available|Start the game from the launcher/i],
        ["not_connected", /room is not connected|connection (dropped|went silent|closed|reset|refused)|timed out|couldn't reach|bad gateway|no network|unreachable|native (closed|failed)|bridge has no dispatcher/i],
        ["own_weekend", /race weekend of its own/i],
        ["live_off", /(live|sessions) (is|are) off|off (in your game )?until (you start it|the game starts) again|race\.puppet\.writes|not laid out as expected|a write did not read back/i],
        ["version", /version of F1 Manager 2024 can't|can't do live weekends|exe is not a known file|unknown build|not in this build|\(unknown build\)|can't play a Multiplayer Career/i],
        ["live_launcher", /launcher core can't show|Live sessions need the newer/i],
        ["live_room", /live sessions can't be joined|isn't live\b.*player/i],
        ["other_mod", /conflicting mod/i],
        ["addons", /room's addons|the registry has no|Get room addons/i],
        ["host_racing", /host is racing the weekend/i],
        ["ended", /host has finished|host is through with the weekend|host's result is in|session with the host's result|host's session is over|finished already|ending already/i],
        ["behind", /still at |Simulate it in your game/i],
        ["ahead", /not at that session|both games are at the same one|next session's set-up screen|host is in its next session/i],
        ["day_taken", /already in the host's career/i],
        ["host_gone", /host (is gone|has left|left)|host's gone/i],
        ["load_first", /load the room's save/i],
        ["taking", /taking the host's career|career is still loading|loading the host's career/i],
        ["host_starting", /(hasn't|has not) started|still joining|no live report yet/i],
        ["slot", /named no slot|slot (name )?the launcher can't use|no slot the launcher|did not save|no saved? career|no save is named|find the saved career|a slot name is/i],
        ["no_career", /no career is loaded|career did not open|no team or manager|needs the stock TeamID|no AI teams manager|did not switch to the career|no world to load into|runs at a career screen|runs from the main menu/i],
        ["season", /season career|\bseason\b.*(not|fail)|not the .* season|unknown career type|saved stage/i],
        ["save_failed", /autosave|save file|save was not written|save did not finish|SaveSlot|step before a save|did not start the save|file did not|career id does not take|save of the received/i],
        ["career_failed", /LoadImage|not an SQLite|image is larger|export (faulted|gave no)|\bimport\b(?!'s)|RebuildCache|ReleaseCache|did not load again|InitLoad|StartGame/i],
        ["day_failed", /AdvanceDays|run stopped at day|is not ahead|has not run a day/i],
        ["session_not_running", /no (race )?session|session is not running|game has no race sim|race weekend does not read|command handlers are not captured|session had already started|no race control incident|session start is held|begin first|weekend's set-ups are not there|left the race weekend|another session/i],
        ["retiring", /car is retiring/i],
        ["in_pits", /already in the pits/i],
        ["no_pit_call", /no pit call/i],
        ["setup_fitting", /still being fitted/i],
        ["setup_garage", /not in its garage/i],
        ["setup_race", /do(es)? not change during a race|set[- ]up (another player's car )?during a session|parc ferme/i],
        ["tyre_set", /that tyre set/i],
        ["not_your_car", /only the player's own team|stays with that player|only for its own player's cars|is not a car index|not in this session|no such car|is a car's order/i],
        ["order_not_taken", /did not take the (order|set-up|part|run plan)|did not take the write|do(es)? not take a write|do(es)? not read|set-up (change|confirm) faulted|the game's .* faulted|did not read back/i],
        ["busy", /\bbusy\b|still in flight|still being sent|already being (sent|started)/i],
        ["trade_unknown", /not a human team/i],
        ["not_in_game", /not armed|did not list|not listed|doesn't list|unknown capability|unknown command|unknown decision|not in memory|ue\.|\bhook\b|not running|not asked for|no WebSocket|is off\b|paused:|std\.career missing|missing$/i],
        ["not_understood", /\b(takes|needs?) |is not a |are not JSON|not a call|not a reply|asked for `|whole number|is live or reload|is its CareerID|no answer for|answered an unknown|is not what the launcher|not found/i],
        ["refused", /room refused it|refused/i]
    ];

    // One line for a choice that did not go through, for any screen that sent it.
    var SAYS = {
        removed: "The host removed you from the room.",
        replaced: "Your room is open in another launcher now.",
        away_too_long: "You were away too long and lost your place in the room.",
        sign_in: "Sign in again in Swofty Launcher.",
        no_access: "Your account can't use F1 Manager 2024 multiplayer yet.",
        launcher_old: "Update Swofty Launcher, then start the game again.",
        room_closed: "The room is closed.",
        launcher_gone: "Swofty Launcher isn't answering. Open it and try again.",
        not_connected: "You're not connected to the room right now. Try again in a moment.",
        own_weekend: "Your game is in a race weekend of its own. Leave it first.",
        live_off: "Live weekends are off in your game until you start it again.",
        version: "Your version of F1 Manager 2024 can't do this yet.",
        live_launcher: "Update Swofty Launcher to join live weekends.",
        live_room: "This weekend isn't live, because one player's game can't show it.",
        other_mod: "Another mod is in the way. Turn it off and start the game again.",
        addons: "Your addons differ from the room's. Get the room's addons in the launcher.",
        host_racing: "The host is racing the weekend. Your game gets the results after it.",
        ended: "The host has finished this session.",
        behind: "The host is ahead. Simulate this session to catch up.",
        ahead: "Your game joins again at the next session.",
        day_taken: "Your day is already with the host. Wait for the next one.",
        host_gone: "The host is gone. The room waits for them.",
        load_first: "Load the room's save first.",
        taking: "The host's career is still opening. Try again after that.",
        host_starting: "The room isn't running yet. Try again in a moment.",
        slot: "The game couldn't find the room's save.",
        no_career: "Open the career first, then try again.",
        season: "The game couldn't set up this season.",
        save_failed: "The game couldn't save. Check that the drive has free space, then try again.",
        career_failed: "The game couldn't open the career it was sent. It is sent again.",
        day_failed: "The game couldn't move on to the next day. Try again.",
        session_not_running: "There is no session running for this.",
        retiring: "This car is retiring and takes no more orders.",
        in_pits: "This car is already in the pits.",
        no_pit_call: "There is no pit stop to cancel.",
        setup_fitting: "The last set-up is still being fitted. Try again in a moment.",
        setup_garage: "The car must be in its garage. Call it in first.",
        setup_race: "The set-up can't change now.",
        tyre_set: "That tyre set can't be used. Pick another one.",
        not_your_car: "Only the player of this car can do that.",
        order_not_taken: "The host's game didn't take this. Try again.",
        busy: "Your last choice is still on its way. Try again in a moment.",
        trade_unknown: "No player has this team.",
        not_in_game: "The game can't do this right now.",
        not_understood: "The game couldn't use this choice.",
        refused: "The room didn't take this.",
        general: "That didn't work. Try again in a moment."
    };

    var STEPS = ["connect", "host", "career"];

    function they(p) {
        return p.host || "the host";
    }

    function They(p) {
        return p.host || "The host";
    }

    function cut(name, most) {
        var letters = Array.from(name || "");
        return letters.length <= most ? letters.join("") : letters.slice(0, most - 3).join("").trim() + "...";
    }

    // There is one host, so their part says as much as a long name.
    function short(name, otherwise) {
        return name && name.length <= NAME_FITS ? name : otherwise;
    }

    function them(p) {
        return p.name || "a player";
    }

    // head and line: the one line at the top of the screen, 14 and 32 characters at most, so that it fits at 1280x720.
    // way: takes the place of line after a while when there is no dialog. title and body: the dialog, at most two short sentences under the title.
    var TEXTS = {
        "closed:removed": {
            tone: "lost", head: "Removed", line: "The host removed you",
            way: "Join another in the launcher",
            title: "The host removed you from the room",
            body: "Your save stays on this PC, but it gets no more of the room's days. You can join another room in the launcher."
        },
        "closed:replaced": {
            tone: "lost", head: "Open elsewhere", line: "It's in another launcher window",
            way: "Or on another PC. Go on there",
            title: "Your room is open in another launcher",
            body: "Nothing is lost: go on in the other launcher window, or on the other PC. To play here instead, see the room page in the launcher."
        },
        "closed:away_too_long": {
            tone: "lost", head: "Away too long", line: "You lost your place in the room",
            way: "Join again in the launcher",
            title: "You were away too long",
            body: "The room goes on and your save is still here. Join again with the room code in the launcher."
        },
        "closed:sign_in": {
            tone: "lost", head: "Signed out", line: "The launcher is signed out",
            way: "Sign in again, then rejoin",
            title: "The launcher is signed out",
            body: "Your save is safe on this PC. Sign in again in the launcher, then join the room again."
        },
        "closed:no_access": {
            tone: "lost", head: "No access", line: "Your account can't join",
            way: "The launcher says why",
            title: "Your account can't join this room",
            body: "Your save is safe on this PC. The room page in the launcher says what is missing."
        },
        "closed:launcher_old": {
            tone: "lost", head: "Update needed", line: "Swofty Launcher is too old",
            way: "Close the game and update it",
            title: "This room needs a newer launcher",
            body: "Your save is safe on this PC. Close the game, update Swofty Launcher and join the room again."
        },
        "closed": function (p) {
            return p.own ? {
                tone: "lost", head: "Room closed", line: "Your career is safe in its save",
                way: "Open it again in the launcher",
                title: "Your room is closed",
                body: "The career is safe in its save. Open the room again in the launcher and give the players the new code."
            } : {
                tone: "lost", head: "Room closed", line: "Your save stays here",
                way: "Ask the host for the new code",
                title: "The room is closed",
                body: "Your save stays on this PC and the host still has the career. Ask them for the new code and join again in the launcher."
            };
        },
        "launcher": function (p) {
            return {
                tone: "lost", head: "Launcher gone", line: "Open Swofty Launcher again",
                way: "Open Swofty Launcher again",
                title: "Swofty Launcher isn't answering",
                body: p.own ? "Your career is safe, but the players wait until the launcher is back. Open it again and it picks up this game by itself."
                    : "Your save is safe, but the room can't reach you. Open the launcher again and it picks up this game by itself."
            };
        },
        "lost": function (p) {
            return {
                tone: "waiting", head: "Reconnecting", line: "Nothing is lost",
                way: "Check internet, it keeps trying",
                // No word here may have a host close a running session, or promise that a restart brings the room back.
                later: "Restart launcher, not the game",
                title: "No connection to the room",
                body: "Your game keeps trying by itself, so check your internet connection. If it stays like this, restart the launcher and leave the game open."
            };
        },
        "launch:create": {
            tone: "lost", head: "No new career", line: "It couldn't be made",
            way: "Close the game, make a new room",
            title: "The new career couldn't be made",
            body: "Your other saves are untouched. Close the game and make the room again in the launcher."
        },
        "launch:season": {
            tone: "lost", head: "No new career", line: "This season couldn't be set up",
            way: "Close the game, make a new room",
            title: "This season couldn't be set up",
            body: "Your other saves are untouched. Close the game and make the room again in the launcher."
        },
        "launch:save": {
            tone: "lost", head: "Not saved", line: "The new career couldn't be saved",
            way: "Free disk space, make a new room",
            title: "The new career couldn't be saved",
            body: "Your other saves are untouched. Check that the drive has free space, then make the room again in the launcher."
        },
        "launch:launcher_old": {
            tone: "lost", head: "Update needed", line: "Swofty Launcher is too old",
            way: "Close the game and update it",
            title: "This room needs a newer launcher",
            body: "Nothing is lost. Close the game, update Swofty Launcher and press Play on the room page."
        },
        "launch": {
            tone: "lost", head: "Not opened", line: "The room's career didn't open",
            way: "Close the game, press Play again",
            title: "The room's career didn't open",
            body: "Your saves are untouched. Close the game and press Play on the room page to try again."
        },
        "addons": function (p) {
            var need = p.missing > 0;
            var what = need ? "Missing here: " + p.names + "." : "Not in the room: " + p.names + ".";
            return {
                tone: "warning", head: "Addons differ", line: "They don't match the room's",
                way: need ? "Get the room's in the launcher" : "Close the game, press Play again",
                title: "Your addons differ from the room's",
                body: what + (need ? " Close the game, choose Get room addons on the room page and press Play."
                    : " Close the game and press Play on the room page; it turns on the right ones.")
            };
        },
        "blocked:version": {
            tone: "lost", head: "Update needed", line: "This version can't play here",
            way: "Update the game and launcher",
            title: "Your version of the game can't join yet",
            body: "Your save is safe, and the others can go on without you. Update the game and the launcher, then press Play again."
        },
        "blocked:launcher_old": {
            tone: "lost", head: "Update needed", line: "Swofty Launcher is too old",
            way: "Close the game and update it",
            title: "This room needs a newer launcher",
            body: "Your save is safe, and the others can go on without you. Close the game, update the launcher and press Play again."
        },
        "blocked:other_mod": {
            tone: "lost", head: "Other mod", line: "It keeps you out of the room",
            way: "Turn it off and start again",
            title: "Another mod is in the way",
            body: "Your save is safe, and the others can go on without you. Close the game, turn the other mod off and press Play again."
        },
        "blocked:live_off": {
            tone: "lost", head: "Restart needed", line: "Live play is off in your game",
            way: "Close the game, press Play again",
            title: "Your game needs a restart",
            body: "Your save is safe, and the others can go on without you. Close the game and press Play on the room page."
        },
        "blocked:career_failed": {
            tone: "lost", head: "Not opened", line: "The host's career didn't open",
            way: "Close the game, press Play again",
            title: "The host's career didn't open",
            body: "Your own saves are untouched. Close the game and press Play on the room page to get it again."
        },
        "blocked": {
            tone: "lost", head: "Can't play", line: "Your game can't play right now",
            way: "Close the game, press Play again",
            title: "Your game can't play in the room",
            body: "Your save is safe, and the others can go on without you. Close the game and press Play on the room page."
        },
        "host_left:alone": function () {
            return { tone: "waiting", head: "Host away", line: "Play on, but these days are lost" };
        },
        "host_left": function (p) {
            return {
                tone: "waiting", head: "Host gone", line: p.works ? "You can keep working" : "The room waits for them",
                way: p.works ? "You can keep working" : "You can also come back later",
                title: They(p) + " is gone",
                body: "The career is safe up to the last finished day, and the room goes on by itself when they are back. " + (p.works ? "Until then you can keep working on this day, or come back later." : "Wait here, or close the game and come back later.")
            };
        },
        "own_weekend": {
            tone: "warning", head: "Own weekend", line: "Leave it to join the host",
            way: "Load the save from before it",
            title: "Your game is in its own race weekend",
            body: "This weekend doesn't count for the room. Go to the main menu and load the room's save from before it; the host's career then opens by itself."
        },
        "no_live:live_off": {
            tone: "warning", head: "Host racing", line: "Restart to join the next one",
            way: "Changes now won't be kept",
            title: "You can't join this weekend live",
            body: "Your game gets the results by itself; changes you make until then are not kept. Start the game again to join the next weekend live."
        },
        "no_live:live_launcher": {
            tone: "warning", head: "Host racing", line: "Update the launcher for the next",
            way: "Changes now won't be kept",
            title: "You can't join this weekend live",
            body: "Your game gets the results by itself; changes you make until then are not kept. Update the launcher to join the next weekend live."
        },
        "no_live:version": {
            tone: "warning", head: "Host racing", line: "You get the results after",
            way: "Changes now won't be kept",
            title: "Your game can't show live weekends yet",
            body: "The host races this one and your game gets the results by itself. Changes you make until then are not kept."
        },
        "no_live:capability": function (p) {
            return p.own ? {
                tone: "warning", head: "Not live", line: "You race, players get results",
                way: "The days work as usual",
                title: "Your game can't share live weekends yet",
                body: "You race the weekends, and the players get the results by themselves. The days between work as usual."
            } : {
                tone: "warning", head: "Not live", line: "You get the host's results",
                way: "The days work as usual",
                title: "Your game can't show live weekends yet",
                body: "The host races the weekends, and your game gets the results by itself. The days between work as usual."
            };
        },
        "no_live": {
            tone: "warning", head: "Host racing", line: "You get the results after",
            way: "Changes now won't be kept",
            title: "This weekend isn't live",
            body: "One player's game can't show it, so the host races and you get the results by themselves. Changes you make until then are not kept."
        },
        "paused": function (p) {
            return {
                tone: "waiting", head: "Room paused", line: "Waiting for " + (cut(p.name, WAITED_FITS) || "a player"),
                way: "It goes on when they are back",
                title: "The room waits for " + them(p),
                body: "Their game can't " + p.can + " yet, and nothing is lost. " +
                    (p.own ? "Wait until they have started it again, or go on without them." : "It goes on by itself when they have started it again.")
            };
        },
        "paused:band": function (p) {
            return {
                tone: "waiting", head: "Room paused", line: "Waiting for " + (cut(p.name, WAITED_FITS) || "a player"),
                title: "Go on without " + them(p) + "?",
                body: "You can also wait until they have started their game again. Nothing is lost either way."
            };
        },
        "join:connect": { tone: "live", head: "Joining", line: "Connecting to the room" },
        "join:host": function (p) { return { tone: "live", head: "Joining", line: "Waiting for " + short(p.host, "the host") + "'s game" }; },
        "join:career": { tone: "live", head: "Joining", line: "Opening the host's career" },
        "join:slow": { tone: "live", head: "Joining", line: "Opening it. Keep the game open" },
        "join:starting": { tone: "live", head: "Starting", line: "The room opens in a moment" },
        "join:stuck": {
            tone: "warning", head: "Joining", line: "The career takes too long",
            way: "Close the game, press Play again",
            title: "The career takes too long to open",
            body: "Nothing is lost. Close the game and press Play on the room page to try again."
        },
        "join:load_first": { tone: "waiting", head: "Joining", line: "Load the room's save" },
        "join:start_again": {
            tone: "warning", head: "Not in yet", line: "Your game isn't in the room yet",
            way: "Close the game, press Play again",
            title: "Your game isn't in the room yet",
            body: "Nothing is lost. If this stays, close the game and press Play on the room page."
        },
        "join": { tone: "live", head: "Joining", line: "Getting the room ready" },
        "behind:ended": { tone: "waiting", head: "Session over", line: "The host has finished it" },
        "behind:ahead": { tone: "waiting", head: "Next session", line: "You join the host again there" },
        "behind": function (p) {
            return { tone: "warning", head: "Host is ahead", line: "Simulate " + (p.stage || "this session") };
        },
        "others": function (p) {
            return {
                tone: "warning", head: "Not live", line: (cut(p.name, NAME_FITS) || "One player") + "'s game can't show it",
                way: p.own ? "They get your results after" : "You get the host's results"
            };
        },
        "core": { tone: "warning", head: "No contact", line: "If this stays, restart the game" },
        "room_gone": { tone: "warning", head: "Race over", line: "Leave to the main menu" },
        "quiet": { tone: "waiting", head: "Race stopped", line: "Waiting for the host" },
        "day_taken": { tone: "waiting", head: "Day sent", line: "Changes now won't be kept" },
        "weak": { tone: "warning", head: "Connection", line: "It is weak. Nothing is lost" }
    };

    var BACK = {
        room: { head: "Back", line: "You're in the room again" },
        launcher: { head: "Back", line: "Swofty Launcher answers again" },
        host: { head: "Back", line: "The host is here again" },
        joined: { head: "Joined", line: "You're in" }
    };

    function clean(text) {
        return String(text === null || text === undefined ? "" : text).replace(/[\[\]<>{}|]/g, "").replace(/\s+/g, " ").trim().slice(0, 32);
    }

    function cause(raw) {
        var text = String((raw && raw.message) || raw || "");
        if (!text.trim())
            return "general";
        for (var i = 0; i < CAUSES.length; i++)
            if (CAUSES[i][1].test(text))
                return CAUSES[i][0];
        return "general";
    }

    function textFor(problem) {
        var t = TEXTS[problem.id + ":" + problem.code] || TEXTS[problem.id];
        return typeof t === "function" ? t(problem.p || {}) : t;
    }

    function list(v) {
        return Array.isArray(v) ? v : [];
    }

    function named(rows) {
        var names = list(rows).slice(0, 3).map(function (a) { return clean(a && (a.name || a.id)) || "an addon"; });
        var more = list(rows).length - names.length;
        return names.join(", ") + (more > 0 ? " and " + more + " more" : "");
    }

    // The part of the room's state this file needs. A field the room does not send yet reads as nothing.
    function facts(state) {
        var s = state || {};
        var live = (s.room && s.live) || null;
        var members = list(live && live.members);
        var me = members.filter(function (m) { return m.id === live.me; })[0] || null;
        var host = members.filter(function (m) { return m.host; })[0] || null;
        var own = me ? !!me.host : !!(s.room && s.room.host);
        var said = list(s.notices).filter(function (n) { return n && n.kind === "host"; })[0];
        var away = !!(live && live.host_left && !own);
        return {
            room: !!s.room,
            own: own,
            host: own || !host ? "" : clean(host.name),
            link: s.link && s.link.state ? String(s.link.state) : "",
            why: s.link && s.link.why ? String(s.link.why) : "",
            error: s.error ? String(s.error) : "",
            live: !!live,
            hostLeft: away,
            alone: away && !!said && /continue works/i.test(String(said.text || "")),
            notLive: live && live.not_live ? String(live.not_live) : "",
            blocked: String((live && live.blocked) || (me && me.blocked) || ""),
            missing: list(me && me.live && me.live.missing).map(String),
            other: me ? members.filter(function (m) { return m !== me && !m.spectator && list(m.live && m.live.missing).some(function (c) { return /^race\./.test(String(c)); }); }).map(function (m) { return clean(m.name); })[0] : undefined,
            paused: live && live.paused ? {
                me: live.paused.member === live.me,
                id: live.paused.member === undefined ? null : live.paused.member,
                name: clean(live.paused.name),
                capability: String(live.paused.capability || "")
            } : null,
            // Work on the current day stays when the host comes back; after Ready, or in a session, it doesn't.
            works: away && !(me && me.ready) && !(live.race && live.race.session),
            session: !!(live && live.race && live.race.session),
            // The line at the top of the race (main.js) says who paused it, or that nothing comes any more.
            stands: !!(live && live.race && (live.race.paused || live.race.frames_stale)),
            loading: !!live && ((s.transfer && s.transfer.total > 0) || live.not_live_kind === "importing" || live.not_live_kind === "joining" || !!(live.day && live.day.advancing)),
            ping: host && !own && typeof host.ping_ms === "number" && host.connected !== false ? host.ping_ms : null,
            launch: s.launch && s.launch.state === "failed" ? { step: String(s.launch.step || ""), why: String(s.launch.why || "") } : null,
            addons: s.addons ? { missing: list(s.addons.missing), other: list(s.addons.other) } : null,
            transfer: s.transfer && s.transfer.total > 0 ? { got: Number(s.transfer.got) || 0, total: Number(s.transfer.total) } : null
        };
    }

    function gameSide(native, feed) {
        return { native: native || "", feed: feed || null };
    }

    function launchCode(f) {
        if (cause(f.launch.why) === "launcher_old")
            return "launcher_old";
        return ["create", "season", "save"].indexOf(f.launch.step) >= 0 ? f.launch.step : "load";
    }

    function notLive(f, found) {
        var code = cause(f.notLive);
        var p = { host: f.host, own: f.own };
        var add = function (id, c) { found.push({ id: id, code: c || null, p: p, raw: f.notLive, known: code !== "general" }); };
        if (f.own)
            return add("join", code === "host_starting" || code === "taking" ? "starting" : "start_again");
        switch (code) {
            case "taking": return add("join", "career");
            case "host_starting": return add("join", "host");
            case "load_first": return add("join", "load_first");
            case "own_weekend": return add("own_weekend");
            case "live_off":
            case "live_launcher":
            case "version": return add("no_live", code);
            case "live_room":
            case "host_racing": return add("no_live", null);
            case "ended":
            case "ahead": return add("behind", code);
            case "behind":
                p.stage = stageIn(f.notLive);
                return add("behind", code);
            case "day_taken": return add("day_taken");
            case "host_gone": return add("host_left", f.alone ? "alone" : null);
            default: return add("join", "start_again");
        }
    }

    // Only a session's own name is taken from the room's sentence.
    function stageIn(raw) {
        var m = /(?:still at|through with) (?:the )?(practice [1-3]|(?:sprint )?qualifying(?: [1-3])?|sprint shootout(?: [1-3])?|sprint race|sprint|race)\b/i.exec(raw);
        return m ? (/^(practice|qualifying)/i.test(m[1]) ? m[1] : "the " + m[1].toLowerCase()) : "";
    }

    function capabilityOnly(missing) {
        return missing.length > 0 && missing.every(function (c) { return c.indexOf("race.") === 0; });
    }

    // Every problem there is now, whatever is on screen.
    function find(f, side) {
        var found = [];
        var p = { host: f.host, own: f.own };
        var add = function (id, code, raw, more) {
            found.push({ id: id, code: code || null, p: Object.assign({}, p, more || {}), raw: raw || "", known: !raw || cause(raw) !== "general" });
        };
        if (!f.room)
            return found;
        if (f.link === "closed")
            add("closed", cause(f.why), f.why);
        if (f.error && cause(f.error) === "launcher_gone")
            add("launcher", null, f.error);
        if (f.link === "down" || (f.link === "connecting" && side.dropped))
            add("lost", null, f.why);
        else if (f.link === "connecting")
            add("join", "connect");
        if (f.launch)
            add("launch", launchCode(f), f.launch.why);
        if (f.addons && f.addons.missing.length + f.addons.other.length)
            add("addons", null, "", { missing: f.addons.missing.length, names: named(f.addons.missing.length ? f.addons.missing : f.addons.other) });
        if (f.blocked)
            add("blocked", cause(f.blocked), f.blocked);
        else if (capabilityOnly(f.missing))
            add("no_live", "capability");
        else if (f.missing.length)
            add("blocked", "version");
        if (f.hostLeft)
            add("host_left", f.alone ? "alone" : null, "", { works: f.works });
        if (f.notLive && !f.blocked && !f.hostLeft)
            notLive(f, found);
        if (f.paused && f.paused.me && !f.blocked && !f.missing.length)
            add("blocked", "version");
        if (f.paused && !f.paused.me)
            add("paused", null, "", { name: f.paused.name, member: f.paused.id, can: CAPABILITY[f.paused.capability] || "play in the room" });
        if (f.other !== undefined && !f.missing.length && !f.session)
            add("others", null, "", { name: f.other });
        if (f.live && (side.native === "down" || side.native === "absent"))
            add("core");
        var feed = side.feed;
        if (feed && !f.own && feed.left)
            add("room_gone");
        else if (feed && !f.own && f.session && feed.quiet && !f.stands)
            add("quiet");
        else if (feed && !f.own && feed.state === "failed")
            add(cause(feed.why) === "live_off" ? "no_live" : "behind", cause(feed.why) === "live_off" ? "live_off" : "ended", feed.why);
        return found;
    }

    function remember() {
        return { seen: {}, drops: [], link: "", dropped: false, weakSince: 0, pingWeak: false, busyUntil: 0, band: false, bandAt: null, acked: {}, open: null, back: null, join: 0 };
    }

    function isBack(what, f) {
        if (what === "launcher")
            return !f.error;
        return f.link === "live" && (what === "room" || (f.live && !f.hostLeft && !f.notLive));
    }

    function weak(mem, f, now) {
        if (f.loading)
            mem.busyUntil = now + LOADED_MS;
        var busy = now < mem.busyUntil;
        if (f.link === "down" && mem.link !== "down" && !busy)
            mem.drops.push(now);
        if (f.link)
            mem.link = f.link;
        mem.drops = mem.drops.filter(function (at) { return now - at < DROPS_MS; });
        if (f.ping !== null && !busy)
            mem.pingWeak = f.ping >= (mem.pingWeak ? PING_FINE : PING_WEAK);
        else
            mem.pingWeak = false;
        if (mem.drops.length >= DROPS)
            mem.weakSince = mem.drops[mem.drops.length - 1];
        return !busy && (mem.pingWeak || (!!mem.weakSince && now - mem.weakSince < WEAK_CALM_MS));
    }

    // What is on screen at `now`, and in how many ms to look again when nothing else happens (null: not before the next
    // change of the room). `ready`: the screen can take a dialog.
    function follow(mem, f, side, now, ready) {
        var due = null;
        var at = function (ms) { if (ms > 0 && (due === null || ms < due)) due = ms; };
        if (f.link === "down")
            mem.dropped = true;
        else if (f.link !== "connecting")
            mem.dropped = false;
        if (mem.band && !side.band)
            mem.bandAt = now;
        mem.band = !!side.band;
        var problems = find(f, Object.assign({}, side, { dropped: mem.dropped }));
        if (weak(mem, f, now)) {
            problems.push({ id: "weak", code: null, p: {}, raw: "", known: true });
            if (!mem.pingWeak)
                at(mem.weakSince + WEAK_CALM_MS - now);
        }
        if (f.ping >= PING_WEAK)
            at(mem.busyUntil - now);
        var active = {};
        problems.forEach(function (pr) {
            if (active[pr.id])
                return;
            active[pr.id] = true;
            var s = mem.seen[pr.id];
            if (!s)
                s = mem.seen[pr.id] = { first: now, shown: false };
            s.off = null;
            s.problem = pr;
        });
        var shown = [];
        Object.keys(mem.seen).forEach(function (id) {
            var s = mem.seen[id];
            var rule = RULES[id];
            if (active[id]) {
                if (now - s.first >= rule.show) {
                    s.shown = !(rule.once && now - s.first >= rule.show + rule.once);
                    if (rule.once && s.shown)
                        at(s.first + rule.show + rule.once - now);
                } else
                    at(s.first + rule.show - now);
            } else {
                if (s.off === null)
                    s.off = now;
                if (now - s.off >= rule.hide) {
                    if (s.shown && !s.told && rule.back && isBack(rule.back, f))
                        mem.back = { key: rule.back, until: now + BACK_MS };
                    delete mem.seen[id];
                    return;
                }
                at(s.off + rule.hide - now);
            }
            if (s.shown)
                shown.push(id);
        });
        shown.sort(function (a, b) { return RULES[a].rank - RULES[b].rank; });
        if (mem.back && now >= mem.back.until)
            mem.back = null;
        var id = shown[0];
        if (!id) {
            mem.open = null;
            if (mem.back) {
                at(mem.back.until - now);
                return { line: { key: "back:" + mem.back.key, id: "back", tone: "ready", head: BACK[mem.back.key].head, text: BACK[mem.back.key].line }, dialog: null, due: due };
            }
            return { line: null, dialog: null, due: due };
        }
        // The band speaks for these. When it goes, its entrance and exit get a moment before the line takes over.
        var told = side.band || (mem.bandAt !== null && now - mem.bandAt < BAND_MS);
        if (told && BAND_SAYS.indexOf(id) >= 0) {
            if (!side.band)
                at(mem.bandAt + BAND_MS - now);
            shown.forEach(function (x) { if (BAND_SAYS.indexOf(x) >= 0) mem.seen[x].told = true; });
            var asks = mem.seen[id].problem.id === "paused" && mem.seen[id].problem.p.own;
            var rest = shown.filter(function (x) { return BAND_SAYS.indexOf(x) < 0; })[0];
            if (!asks && !rest) {
                mem.open = null;
                return { line: null, dialog: null, due: due };
            }
            if (!asks)
                id = rest;
        } else {
            told = false;
        }
        mem.back = null;
        var s = mem.seen[id];
        var pr = s.problem;
        var silent = told && id === "paused";
        if (silent)
            pr = Object.assign({}, pr, { code: "band" });
        if (id === "join" && (pr.code === "career" || pr.code === "host" || pr.code === "starting")) {
            if (mem.joinCode !== pr.code) {
                mem.joinCode = pr.code;
                mem.join = now;
            }
            if (pr.code === "career" && !f.transfer) {
                var lasted = now - mem.join;
                if (lasted >= SLOW_MS)
                    pr = Object.assign({}, pr, { code: lasted >= STUCK_MS ? "stuck" : "slow" });
                at(mem.join + SLOW_MS - now);
                at(mem.join + STUCK_MS - now);
            }
            if (pr.code === "starting") {
                if (now - mem.join >= SLOW_MS)
                    pr = Object.assign({}, pr, { code: "start_again" });
                at(mem.join + SLOW_MS - now);
            }
        } else {
            mem.joinCode = null;
        }
        var text = textFor(pr);
        var key = pr.id + ":" + (silent ? "" : pr.code || "");
        var line = { key: key, id: pr.id, tone: text.tone, head: text.head, text: text.line, step: null, value: null };
        if (id === "join") {
            var step = STEPS.indexOf(pr.code === "slow" ? "career" : pr.code);
            if (step >= 0)
                line.step = step;
            if (pr.code === "career" && f.transfer)
                line.value = Math.min(1, Math.max(0, f.transfer.got / f.transfer.total));
        }
        // The host's own race keeps running under a dialog, so nothing covers it.
        var screen = RULES[id].screen;
        if (mem.key !== key) {
            mem.key = key;
            mem.keyAt = now;
        }
        // Joining goes through steps, so only the time in this one counts.
        var since = id === "join" ? mem.keyAt : s.first;
        var may = screen !== undefined && !!text.title && !(f.own && f.session);
        var acked = mem.acked[key] !== undefined && now - mem.acked[key] < AGAIN_MS;
        var timed = screen !== undefined && !!text.title && active[id];
        if (timed && now - since < screen)
            at(since + screen - now);
        // What to do comes after what happened, once that could be read.
        var swap = Math.max(screen || 0, RULES[id].show + READ_MS);
        if (text.way && active[id] && now - since < swap)
            at(since + swap - now);
        if (text.later && active[id] && now - since < LATER_MS)
            at(since + LATER_MS - now);
        var open = may && !acked && (mem.open === key || (active[id] && ready && now - since >= screen));
        mem.open = open ? key : null;
        return {
            line: silent ? null : line,
            dialog: open ? { key: key, id: pr.id, tone: text.tone, title: text.title, body: text.body, without: pr.id === "paused" && pr.p.own ? pr.p.member : null, name: pr.p.name } : null,
            long: !silent && text.way && now - since >= swap ? (text.later && now - since >= LATER_MS ? text.later : text.way) : null,
            raw: pr.known ? "" : pr.raw,
            due: due
        };
    }

    function acknowledge(mem, key, now) {
        mem.acked[key] = now;
        if (mem.open === key)
            mem.open = null;
    }

    function enterKind(line) {
        if (line.id === "back")
            return "connection-back";
        return line.id === "lost" || line.id === "launcher" || line.id === "host_left" || line.id === "closed" ? "connection-lost" : "drop";
    }

    function Line(props) {
        var h = Kit.h;
        var l = props.line;
        if (!l)
            return null;
        var steps = typeof l.step === "number" && (l.value === null || l.value === undefined);
        var own = { value: l.value, at: steps ? l.step : undefined, of: steps ? STEPS.length : undefined };
        var box = { className: Kit.cls("f1m-link", props.low && "f1m-link-low", props.page && "f1m-link-page", props.under && "f1m-link-under"), ref: props.lineRef };
        // Nothing comes back when the game's banner style is not there. The line still has to say it then.
        var banner = Kit.Banner ? Kit.Banner(Object.assign({ title: l.head, text: props.long || l.text, tone: l.tone }, own)) : null;
        if (banner)
            return h("div", box, banner);
        var bar = steps || typeof l.value === "number";
        return h("div", box,
            h("div", { className: "f1m-link-own" },
                h("div", { className: "f1m-link-words" },
                    h("div", { className: Kit.cls("f1m-link-head", "mp-tone-" + l.tone) }, l.head),
                    h("div", { className: "f1m-link-text" }, props.long || l.text)),
                bar ? h(Kit.Rule, Object.assign({ tone: l.tone }, own)) : null));
    }

    function Dialog(props) {
        var d = props.dialog;
        var game = props.game;
        // Always the same element: a mount that starts as nothing is not taken down with the room, and an open box would stay.
        if (!d || !game)
            return Kit.h("div", null);
        var buttons = [{ label: "OK", onSelect: props.onOk }];
        if (d.without)
            buttons = [{ label: "Go on without " + (d.name || "them"), onSelect: props.onWithout }, { label: "Wait", onSelect: props.onOk }];
        buttons.forEach(function (b) { b.modifiers = "mp-names"; });
        // The kit loads the letters a name needs once it has read the text; the title is read by richText below.
        if (Kit.model && Kit.model.gameText)
            [d.body, d.name].forEach(function (text) { Kit.model.gameText(text); });
        return Kit.h("div", null, Kit.h(game.Box, {
            modifiers: "mp-names",
            showDialog: !props.closing,
            status: d.tone === "lost" ? game.Status.DialogNegative : game.Status.DialogNeutral,
            icon: "img/icons/" + (Kit.ICONS[d.tone] || "info") + ".svg",
            // The game reads a title as HTML, and a player's name can be in it.
            title: Kit.model && Kit.model.richText ? Kit.model.richText(d.title) : d.title.replace(/&/g, "&amp;").replace(/</g, "&lt;"),
            description: d.body,
            defaultButtons: buttons,
            onDefaultOK: props.onOk,
            layerPriority: game.layer,
            onCloseAnimationFinished: props.onClosed
        }));
    }

    // The band of module waiting: { up: bool, watch: function (fn) -> undo }. The frame hands it over while that module is
    // in, and null when it is off or failed, so this line then speaks for itself.
    var band = null;
    var unband = null;
    var onBand = null;

    function hear(next) {
        next = next && typeof next.watch === "function" ? next : null;
        if (next === band)
            return;
        if (unband)
            unband();
        band = next;
        unband = band ? band.watch(function () { if (onBand) onBand(); }) : null;
        if (onBand)
            onBand();
    }

    function mount(std, store, act) {
        var off = false;
        var mem = remember();
        var release = Kit.use(std);
        var now = function () { return Date.now(); };
        var f = facts(store.get());
        var native = std.native || null;
        var side = gameSide(native && native.state, null);
        var game = null;
        var timer = null;
        var leaving = null;
        var closing = null;
        var line = null;
        var dialog = null;
        var el = null;
        var entering = null;
        var logged = {};
        var count = 0;
        var gone = [];
        var placed = "";

        // The game's Preact draws an update later, so a new line is animated when its element arrives.
        var setLine = function (node) {
            el = node;
            enterLine();
        };
        var lineUi = std.ui.mount("screen.top", Line, { line: null, long: null, low: false, page: false, under: false, lineRef: setLine }, { live: false });
        var dialogUi = !OPTIONS.dialog ? null : std.ui.mount("screen", Dialog, { dialog: null, game: null, closing: false }, { live: false });

        function enterLine() {
            if (!el || !entering)
                return;
            var kind = entering;
            entering = null;
            Motion.enter(el, kind.name, kind.sound ? undefined : { sound: false });
        }

        function drop(handle) {
            if (handle && typeof handle.remove === "function")
                handle.remove();
        }

        function ready() {
            var s = std.screen;
            return !!s && (s.view === "RaceWeekend" || s.is("hub") || s.is("mainmenu"));
        }

        function log(raw) {
            if (!raw || logged[raw] || count >= LOGGED)
                return;
            logged[raw] = true;
            count += 1;
            std.log.warn("room link: a reason without a text of its own: " + raw);
        }

        function drawLine(next, long, quiet) {
            var was = line;
            if (!next) {
                entering = null;
                if (!was || leaving)
                    return;
                Motion.leave(el, "fade");
                leaving = std.after(LEAVE_MS, function () {
                    leaving = null;
                    line = null;
                    Motion.stop(el);
                    lineUi.update({ line: null, long: null });
                });
                return;
            }
            // The game's race control banner has the top of the race screen, so the line stands under its place there.
            var where = Place.view(std);
            var page = where === "page";
            var low = !!where && !page;
            // The session options have their heading in the middle, where the line is elsewhere.
            var under = !!std.screen && std.screen.weekend === "SessionOptions";
            var wasLeaving = !!leaving;
            drop(leaving);
            leaving = null;
            if (wasLeaving)
                Motion.stop(el);
            var same = was && was.key === next.key && was.text === next.text && was.step === next.step && was.value === next.value && was.long === long && was.low === low && was.page === page && was.under === under;
            line = Object.assign({ long: long, low: low, page: page, under: under }, next);
            if (same && !wasLeaving)
                return;
            if (!was || was.id !== next.id || wasLeaving)
                entering = { name: quiet ? "drop" : enterKind(next), sound: !quiet };
            lineUi.update({ line: next, long: long, low: low, page: page, under: under });
            enterLine();
        }

        function endDialog() {
            drop(closing);
            closing = null;
            dialog = null;
            dialogUi.update({ dialog: null, closing: false });
            look();
        }

        function drawDialog(next) {
            if (next && closing)
                return;
            if (next && dialog && dialog.key === next.key && dialog.body === next.body)
                return;
            if (next) {
                dialog = next;
                dialogUi.update({ dialog: next, game: game, closing: false, onOk: ok, onWithout: without, onClosed: closed });
            } else if (dialog && !closing) {
                closing = std.after(CLOSE_MS, endDialog);
                dialogUi.update({ closing: true });
            }
        }

        function closed() {
            if (closing)
                endDialog();
        }

        function ok() {
            if (!dialog || closing)
                return;
            acknowledge(mem, dialog.key, now());
            look();
        }

        function without() {
            if (!dialog || closing)
                return;
            var id = dialog.without;
            ok();
            if (id && act && typeof act.advance === "function")
                act.advance({ without: [id] }).then(function (r) { if (r && !r.ok) log(cause(r.reason) === "general" ? r.reason : ""); }, function () { return null; });
        }

        // One line at a time in a race weekend: a red flag goes before all of ours but real trouble. With the game's screens
        // hidden, and over its pages, only trouble stands; there in the banner's place while that is free.
        function mayStand(next) {
            var trouble = !!next && TROUBLE.indexOf(next.id) >= 0;
            var race = !!std.screen && std.screen.view === "RaceWeekend";
            Place.claim("link", next && race ? (trouble ? "trouble" : next.id === "weak" ? "weak" : "note") : null);
            if (!race)
                return true;
            var where = Place.view(std);
            if (trouble)
                return where !== "page" || !Place.taken();
            return where !== "page" && where !== "hidden" && !outranked() && !(next && next.id === "weak" && Place.claimed("line", "link"));
        }

        // The page's own line has something that goes before our smaller words.
        function outranked() {
            return Place.claimed("must") || Place.claimed("trouble", "link");
        }

        function placeKey() {
            var where = Place.view(std);
            return [where, outranked(), Place.claimed("line", "link"), where === "page" && Place.taken()].join();
        }

        function look() {
            if (off)
                return;
            drop(timer);
            timer = null;
            var view = follow(mem, f, Object.assign({}, side, { band: !!(band && band.up) }), now(), ready());
            log(view.raw);
            var boxed = !!view.dialog && !!game;
            var hadDialog = !!dialog;
            placed = placeKey();
            var stands = mayStand(boxed ? null : view.line);
            drawLine(boxed || !stands ? null : view.line, game ? null : view.long || null, hadDialog);
            drawDialog(boxed ? view.dialog : null);
            if (view.due !== null)
                timer = std.after(Math.max(50, view.due), look);
        }

        gone.push(store.watch(facts, function (next) {
            f = next;
            look();
        }));
        if (std.events && std.events.on) {
            gone.push(std.events.on("screen", look));
            gone.push(std.events.on("poll", function () { if (placeKey() !== placed) look(); }));
        }
        if (native && typeof native.on === "function") {
            gone.push(native.on("connection", function (c) {
                side = gameSide(c && c.state, side.feed);
                look();
            }));
            gone.push(native.on("race.puppet_feed", function (feed) {
                side = gameSide(side.native, feed ? { state: String(feed.state || ""), quiet: !!feed.quiet, left: !!feed.left, why: String(feed.why || "") } : null);
                look();
            }));
        }
        if (OPTIONS.dialog && std.game && typeof std.game.require === "function")
            Promise.all([DIALOG, DIALOG_TYPES, LAYERS].map(function (m) { return std.game.require(m); })).then(function (ms) {
                if (off || !ms[0] || !ms[0].ModalHorizontalDialogBox || !ms[1] || !ms[1].EDialogStatus || !ms[2] || !ms[2].VoltaLayerPriority)
                    return;
                game = { Box: ms[0].ModalHorizontalDialogBox, Status: ms[1].EDialogStatus, layer: ms[2].VoltaLayerPriority.DialogBox };
                look();
            }).then(null, function (e) { std.log.warn("room link: the game's dialog is not there, the line is used: " + ((e && e.message) || e)); });
        onBand = look;
        look();

        return function () {
            off = true;
            if (onBand === look)
                onBand = null;
            Place.claim("link", null);
            [timer, leaving, closing].forEach(drop);
            gone.forEach(function (undo) {
                if (typeof undo === "function")
                    undo();
                else
                    drop(undo);
            });
            if (el)
                Motion.stop(el);
            lineUi.remove();
            if (dialogUi)
                dialogUi.remove();
            release();
        };
    }

    return {
        id: "link",
        model: {
            OPTIONS: OPTIONS, RULES: RULES, TEXTS: TEXTS, SAYS: SAYS, CAUSES: CAUSES,
            cause: cause,
            // The player's text for any reason the room, the launcher or the game gives.
            say: function (raw) { return SAYS[cause(raw)]; },
            textFor: textFor, facts: facts, gameSide: gameSide, find: find, remember: remember, follow: follow, acknowledge: acknowledge
        },
        hear: hear,
        mount: mount
    };
});
