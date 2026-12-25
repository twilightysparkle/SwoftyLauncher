// The room's pause in the game's own race: this player's pause button goes to the host's game as an order, and a pause or
// resume by any player is pressed here too, so the game's own button always shows how the room stands. It draws nothing.
// A room that knows no such pause (an older one) leaves the button as it is: it then pauses this game only. The host's
// game also stands while one of its own screens is open, so the room is paused for as long.
// When both cores can (`race.stands`), a guest's session stands and goes on with the host's by itself, whatever holds it.
// Nothing of a guest's own stops its picture then, so its set-up and strategy screens pause the room.
// When the host's launcher knows it (`race.holds`), such a screen holds the session until its player closes it, and the
// button of another ends no such pause. The host can go on without a player who has one open for long.
define(["./redflag", "./native"], function (RedFlag, Native) {
    "use strict";

    var EVENTS = "project/modules/raceWeekend/RaceWeekendEvents";
    // The layer of the player's own button. The game holds its menus and questions on others.
    var USER = 2;
    // PauseLayer in the game's GameTypes.js: the strategy editor, the pit options (with the set-up), the race screen's
    // options menu, the part warehouse, the questions about either car, and the strategy choice.
    var SCREENS = [7, 8, 9, 16, 17, 18, 19];
    // The guest's screens that pause the room, and what the room calls them.
    var PIT_OPTIONS = 8;
    var STRATEGY_CHOICE = 19;
    var WHY = { 7: "strategy", 8: "setup", 19: "strategy" };
    // The same screens by the game's own names for them.
    var HOLDS = { PitOptions: "setup", StrategyViewSelection: "strategy", StrategyViewEditor: "strategy" };
    var IN = { setup: "in the set-up", strategy: "in the strategy" };
    var NAV = "project/utils/RaceWeekendNavigation";
    var IDS = "project/data/RaceWeekendScreens";
    var ENGINE = "common/core/Engine";
    var STAGE = "project/modules/raceWeekend/utils/StageManager";
    var PIT_VIEW = "project/modules/raceWeekend/PitOptionsView";
    var PANEL = "project/modules/raceWeekend/controlPanel/ControlPanel";
    // The host keeps a press that comes within 2 s of the last one until those are over.
    var ANSWER_MS = 4000;
    var NOTE_MS = 6000;
    var LET_GO_MS = 10000;
    var RETRY_MS = 1000;
    // By then the room has what this player's launcher took, a screen closed after a moment too.
    var CHECK_MS = 5000;
    // The host's launcher counts for itself, from a moment after the time it names.
    var LATE_MS = 500;

    function meIn(live) {
        return ((live && live.members) || []).filter(function (m) { return m.id === live.me; })[0] || null;
    }

    function racing(live) {
        var me = meIn(live);
        return !!(me && live.race && live.race.session && !live.host_left && (me.host || !live.not_live));
    }

    // The room's pause while this player's game is in the room's session, or null. Without the launcher or the room's
    // connection the last one known holds nobody.
    function roomPause(state) {
        var live = state && state.live;
        var there = !!state && !state.error && (!state.link || state.link.state === "live");
        return there && racing(live) && live.race.pause ? live.race.pause : null;
    }

    function stands(live) {
        return racing(live) && live.race.stands === true;
    }

    // The screens that hold the room's session, or null in a room that knows no such hold.
    function holdsOf(state) {
        var holds = roomPause(state) ? state.live.race.holds : null;
        return holds && Array.isArray(holds.open) ? holds : null;
    }

    function others(state) {
        var holds = holdsOf(state);
        return holds ? holds.open.filter(function (h) { return h.by !== state.live.me; }) : [];
    }

    function waitText(state) {
        var list = others(state);
        return !list.length ? null : "Waiting for " + (list[0].who || "a player") + ": " + (IN[list[0].why] || "in a screen") +
            (list.length > 1 ? ", and " + (list.length - 1) + " more" : "");
    }

    // Whether the host can go on without a player now.
    function late(state, now) {
        var me = meIn(state && state.live);
        return !!(me && me.host) && others(state).some(function (h) { return now - h.at >= holdsOf(state).go_on_after_ms + LATE_MS; });
    }

    // The host's race stands before its lights on the button's own layer. Its launcher ends that, not a pause that is over.
    function atLights(state) {
        return !!(roomPause(state) && state.live.race.lights);
    }

    // The race stands on although nobody is waited for: a page before this one pressed the button for a pause of the room's,
    // and only the button ends that.
    function stillPaused(state) {
        var pause = roomPause(state);
        return !!pause && !pause.on && state.live.race.still_paused === true;
    }

    function keyOf(pause) {
        return pause ? [!!pause.on, pause.at, pause.by].join("|") : null;
    }

    // What the host's page answers to: a new connection, and a session whose pause nobody follows yet.
    function greeting(state) {
        var live = state && state.live;
        var me = meIn(live);
        if (!me || !me.host)
            return null;
        return String((state.link && state.link.state) || "") + "|" + (racing(live) && !live.race.pause);
    }

    var current = null;

    function mount(std, store, act) {
        if (!std.screen || std.screen.view !== "RaceWeekend" || !std.game || typeof std.game.require !== "function" ||
            !std.native || typeof std.native.on !== "function" || !act || typeof act.pause !== "function")
            return function () { };
        var game = null;
        var gone = false;
        var ours = false;
        // How this game's own button stands, and whether that came from the room.
        var on = false;
        var fromRoom = false;
        var waiting = null;
        var note = null;
        // The screens that are open, whether the room's pause is theirs, and the order for it on its way.
        var open = {};
        var held = false;
        var asking = null;
        var undo = [];
        // For a room with holds: the game's screen now, whether it is one that holds the session, what the room was told of
        // it, and the last time the host went on without this player.
        var at = "";
        var counts = false;
        var told;
        var letGo;
        var greeted = 0;
        var met = false;
        var again = null;
        var check = null;
        var pits = null;
        var way = null;
        var panels = [];
        var native = Native.create(std);

        function set(value) {
            ours = true;
            try {
                game.SimPauseChange(value, USER);
                on = value;
            } catch (e) {
                std.log.warn("room pause: the game's own pause failed", e);
            }
            ours = false;
        }

        function endPause() {
            if (gone || !game || !stillPaused(store.get()))
                return false;
            on = true;
            set(false);
            return !on;
        }

        function isHost(live) {
            return !!(meIn(live) || {}).host;
        }

        function mine(pause, live) {
            return !!(pause && pause.on && pause.by === live.me);
        }

        function ask(value, why) {
            if (asking)
                asking.timer.remove();
            var asked = asking = { on: value, timer: null };
            function done() {
                if (gone || asking !== asked)
                    return;
                asked.timer.remove();
                asking = null;
                if (!value) {
                    held = false;
                    follow();
                }
            }
            asked.timer = std.after(ANSWER_MS, done);
            act.pause(why ? { on: value, why: why } : { on: value }).then(function (r) {
                if (!r || !r.ok)
                    done();
            });
        }

        // Pauses the room while one of the host's screens is open, and ends only that pause.
        function stand(pause, live) {
            // The core of a host tells the room itself that its session stands.
            if (!pause || isHost(live) === stands(live))
                return;
            if (asking && asking.on === !!pause.on && (asking.on || pause.by === live.me)) {
                asking.timer.remove();
                asking = null;
            }
            if (!isHost(live)) {
                // Another player went on: this one's screen stays open over the running session.
                if (held && !asking && !mine(pause, live))
                    held = false;
            } else if (Object.keys(open).length) {
                if (!pause.on && !(asking && asking.on)) {
                    held = true;
                    ask(true);
                }
            } else if (held && pause.on && pause.by !== live.me) {
                held = false;
            } else if (held && !asking) {
                if (pause.on)
                    ask(false);
                else
                    held = false;
            }
        }

        function say(text, ms) {
            note = text ? { text: text, until: Date.now() + ms } : null;
        }

        function host(live) {
            return (((live && live.members) || []).filter(function (m) { return m.host; })[0] || {}).name || "The host";
        }

        function tellScreen(why) {
            var was = told;
            var order = { on: !!why, why: why || was || "setup", screen: true };
            told = why;
            act.pause(order).then(function (r) {
                if (gone || told !== why)
                    return;
                if (r && r.ok)
                    return checkLater();
                // The next look says it again.
                told = undefined;
                if (again)
                    again.remove();
                again = std.after(RETRY_MS, function () { again = null; look(); });
            });
        }

        // An order can still get lost between this player's launcher and the host's.
        function checkLater() {
            if (check)
                check.remove();
            check = std.after(CHECK_MS, function () {
                check = null;
                told = undefined;
                look();
            });
        }

        // Tells the room which of this player's screens is open, and closes it when the host went on without them.
        function look() {
            var state = store.get();
            var holds = holdsOf(state);
            if (gone || again || !holds || (isHost(state.live) && (!met || greeted !== 0)))
                return;
            var me = state.live.me;
            var why = (counts && !(meIn(state.live) || {}).spectator && HOLDS[at]) || null;
            var went = (holds.let_go && holds.let_go[me]) || null;
            if (went && went !== letGo) {
                letGo = went;
                told = null;
                if (why) {
                    say(host(state.live) + " went on without waiting. Only what you had confirmed counts.", LET_GO_MS);
                    close();
                }
                return;
            }
            letGo = went;
            if (told === undefined)
                told = (holds.open.filter(function (h) { return h.by === me; })[0] || {}).why || null;
            if (why !== told)
                tellScreen(why);
        }

        // As the game's own way back does it, so nothing stays half chosen: not what the player hasn't confirmed, nor the new
        // front wing the game picks by itself for a badly damaged one as the screen opens.
        function close() {
            var from = at;
            counts = false;
            if (!way)
                return;
            try {
                if (from === "PitOptions") {
                    var helper = pits && pits._pitHelper;
                    if (!way.engine || !helper || !(helper.carID >= 0))
                        return std.log.warn("room pause: the set-up screen stays open, its car isn't known");
                    way.engine.sendEvent("ClosePitOptions");
                    if (helper.hasChanges || !way.stage || !way.stage.isRaceStage())
                        way.engine.sendEvent("CancelActiveSessionSetup", helper.carID);
                }
                way.nav.set(way.ids.Race);
                // The strategy choice lets go of the session only on its own way back.
                if (HOLDS[from] === "strategy" && game) {
                    ours = true;
                    game.SimPauseChange(false, STRATEGY_CHOICE);
                }
            } catch (e) {
                std.log.warn("room pause: the game's screen didn't close", e);
            }
            ours = false;
        }

        function shows(now) {
            var session = std.race && std.race.session;
            var held = !!HOLDS[now.name];
            // One that came by itself or with a red flag is no player's: nobody may be there to close it.
            counts = held && (HOLDS[at] ? counts : !(session && session.redFlag) && !(now.name === "PitOptions" && RedFlag.cameByItself()));
            at = now.name;
            look();
        }

        // A press of play while a screen holds the session: it ends the button's own pause and nothing else.
        function refused() {
            var state = store.get();
            var holds = holdsOf(state);
            if (!holds || !holds.open.length || (meIn(state.live) || {}).spectator)
                return false;
            say(waitText(state), NOTE_MS);
            act.pause({ on: false });
            return true;
        }

        // The game's button turned over before it asked.
        function turnBack() {
            panels = panels.filter(function (p) { return p.base; });
            panels.forEach(function (p) { p.setState({ paused: true }); });
        }

        function screen(layer, value) {
            // The room hears of those by themselves.
            if (value && WHY[layer] && holdsOf(store.get()))
                return;
            var session = std.race && std.race.session;
            var state = store.get();
            var live = state.live;
            var pause = roomPause(state);
            var guest = stands(live) && !isHost(live);
            if (guest && (!WHY[layer] || meIn(live).spectator))
                return;
            // A guest's pit options the page opened at a red flag: nobody may be there to close them.
            var itself = layer === PIT_OPTIONS && RedFlag.cameByItself();
            if (value) {
                if (guest && itself)
                    return;
                // The red flag opens the pit options by itself, and the game holds the session for them.
                if (session && session.redFlag)
                    return;
                open[layer] = true;
                if (guest && pause && !pause.on && !held) {
                    held = true;
                    ask(true, WHY[layer]);
                }
            } else if (open[layer]) {
                delete open[layer];
                // The pause may still be on its way.
                if (!Object.keys(open).length && ((asking && asking.on) || (guest && held && mine(pause, live))))
                    ask(false);
            } else {
                return;
            }
            follow();
        }

        function onlyMine(state) {
            var holds = holdsOf(state);
            return !!holds && holds.open.length > 0 && !others(state).length;
        }

        function follow() {
            if (gone || !game || waiting)
                return;
            var state = store.get();
            var pause = roomPause(state);
            stand(pause, state.live);
            if (stands(state.live) && !isHost(state.live)) {
                fromRoom = false;
                return;
            }
            // The host's screen holds its game already.
            if (pause && pause.on && (held || onlyMine(state)))
                return;
            if (pause && !pause.on && atLights(state))
                return;
            if (pause) {
                fromRoom = true;
                if (!!pause.on !== on)
                    set(!!pause.on);
            } else if (fromRoom) {
                fromRoom = false;
                if (on)
                    set(false);
            }
        }

        function answered(asked) {
            if (gone || waiting !== asked)
                return;
            asked.timer.remove();
            waiting = null;
            var pause = roomPause(store.get());
            if (pause && !!pause.on !== asked.on)
                note = { on: !!pause.on, until: Date.now() + NOTE_MS };
            follow();
        }

        function pressed(value) {
            on = value;
            note = null;
            held = false;
            var state = store.get();
            var pause = roomPause(state);
            if (!pause || (meIn(state.live) || {}).spectator)
                return;
            if (!value && refused())
                return follow();
            if (waiting)
                waiting.timer.remove();
            var asked = waiting = { on: value, timer: null };
            asked.timer = std.after(ANSWER_MS, function () { answered(asked); });
            act.pause({ on: value }).then(function (r) {
                if (!r || !r.ok)
                    answered(asked);
            });
        }

        function greet() {
            if (gone || !game || greeting(store.get()) === null)
                return;
            // The host's launcher forgets this player's screens with it, and hears of an open one anew.
            greeted += 1;
            told = null;
            act.pause({ holds: true, lights: true }).then(function () {
                greeted -= 1;
                met = true;
                look();
            });
        }

        function off(handle) {
            undo.push(function () {
                if (typeof handle === "function")
                    handle();
                else if (handle && typeof handle.remove === "function")
                    handle.remove();
            });
        }

        off(std.native.on("race.local_command", function (d) {
            if (ours || gone || !d || d.command !== "pause" || !d.args)
                return;
            if (d.args.layer === USER)
                pressed(!!d.args.value);
            else if (SCREENS.indexOf(d.args.layer) >= 0)
                screen(d.args.layer, !!d.args.value);
        }));
        off(store.watch(function (s) { return (s && s.live && s.live.race && s.live.race.session) || null; }, function () {
            open = {};
            held = false;
            if (asking)
                asking.timer.remove();
            asking = null;
        }));
        off(store.watch(function (s) { return JSON.stringify(holdsOf(s)); }, function () {
            look();
            // Another's screen beside the host's own keeps the host's game paused after its own is closed.
            follow();
        }));
        off(store.watch(function (s) { return keyOf(roomPause(s)); }, function () {
            var state = store.get();
            var pause = roomPause(state);
            // Only the answer to this player's press before the newest one.
            if (waiting && pause && pause.by === state.live.me && !!pause.on !== waiting.on)
                return;
            if (waiting)
                answered(waiting);
            else
                follow();
        }));
        off(store.watch(atLights, follow));
        off(store.watch(stillPaused, endPause));
        off(store.watch(greeting, greet));
        std.game.require(EVENTS).then(function (m) {
            if (gone || !m || typeof m.SimPauseChange !== "function")
                return;
            game = m;
            var stock = m.SimPauseChange;
            var press = function (value, layer) {
                if (!gone && !ours && layer === USER && !value && refused())
                    return turnBack();
                return stock.apply(this, arguments);
            };
            m.SimPauseChange = press;
            undo.push(function () { if (m.SimPauseChange === press) m.SimPauseChange = stock; });
            greet();
            follow();
            endPause();
        }, function () { return null; });

        Promise.all([NAV, IDS, ENGINE, STAGE].map(function (id) { return std.game.require(id); })).then(function (m) {
            if (m[0] && typeof m[0].set === "function" && m[1] && m[1].ScreenID)
                way = {
                    nav: m[0], ids: m[1].ScreenID, engine: m[2] && typeof m[2].sendEvent === "function" ? m[2] : null,
                    stage: (m[3] && m[3].StageManager) || null
                };
        }, function (e) { std.log.warn("room pause: the game's screens can't be closed", e); });
        native.wrap(PANEL, "ControlPanel", {
            inner: true,
            when: function (props, self) {
                if (panels.indexOf(self) < 0)
                    panels = panels.filter(function (p) { return p.base; }).concat([self]);
                return false;
            }
        });
        native.wrap(PIT_VIEW, "PitOptionsView", {
            inner: true,
            when: function (props, self) {
                pits = self;
                return false;
            }
        });
        native.watchScreen(shows);

        var part = {
            late: function (now) { return late(store.get(), now); },
            goOn: function () { return act.pause({ go_on: true }); },
            endPause: endPause,
            note: function (now) {
                if (note && note.text)
                    return now < note.until ? note.text : null;
                return note && now < note.until ? "The session is still " + (note.on ? "paused" : "running") + ". Try again in a few seconds." : null;
            }
        };
        current = part;

        return function () {
            var state = store.get();
            if (game && fromRoom && on && !((roomPause(state) || {}).on === false && atLights(state)))
                set(false);
            if (held && (asking || mine(roomPause(state), state.live)))
                act.pause({ on: false });
            if (told && holdsOf(state))
                act.pause({ on: false, why: told, screen: true });
            gone = true;
            if (again)
                again.remove();
            if (check)
                check.remove();
            native.remove();
            if (asking)
                asking.timer.remove();
            asking = null;
            if (waiting)
                waiting.timer.remove();
            waiting = null;
            undo.splice(0).forEach(function (f) { f(); });
            if (current === part)
                current = null;
        };
    }

    return {
        id: "pause", mount: mount,
        note: function (now) { return current ? current.note(now) : null; },
        late: function (now) { return !!current && current.late(now); },
        goOn: function () { return current ? current.goOn() : Promise.resolve(null); },
        endPause: function () { return !!current && current.endPause(); },
        model: { roomPause: roomPause, stillPaused: stillPaused, greeting: greeting, waitText: waitText, late: late }
    };
});
