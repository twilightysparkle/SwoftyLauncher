// The room's pause in the game's own race: this player's pause button goes to the host's game as an order, and a pause or
// resume by any player is pressed here too, so the game's own button always shows how the room stands. It draws nothing.
// A room that knows no such pause (an older one) leaves the button as it is: it then pauses this game only. The host's
// game also stands while one of its own screens is open, so the room is paused for as long.
// When both cores can (`race.stands`), a guest's session stands and goes on with the host's by itself, whatever holds it.
// Nothing of a guest's own stops its picture then, so its set-up and strategy screens pause the room.
define([], function () {
    "use strict";

    var EVENTS = "project/modules/raceWeekend/RaceWeekendEvents";
    // The layer of the player's own button. The game holds its menus and questions on others.
    var USER = 2;
    // PauseLayer in the game's GameTypes.js: the strategy editor, the pit options (with the set-up), the race screen's
    // options menu, the part warehouse, the questions about either car, and the strategy choice.
    var SCREENS = [7, 8, 9, 16, 17, 18, 19];
    // The guest's screens that pause the room, and what the room calls them.
    var WHY = { 7: "strategy", 8: "setup", 19: "strategy" };
    // The host keeps a press that comes within 2 s of the last one until those are over.
    var ANSWER_MS = 4000;
    var NOTE_MS = 6000;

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

        function screen(layer, value) {
            var session = std.race && std.race.session;
            var state = store.get();
            var live = state.live;
            var pause = roomPause(state);
            var guest = stands(live) && !isHost(live);
            if (guest && (!WHY[layer] || meIn(live).spectator))
                return;
            if (value) {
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
            if (pause && pause.on && held)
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
            if (!gone && game && greeting(store.get()) !== null)
                act.pause({});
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
        off(store.watch(greeting, greet));
        std.game.require(EVENTS).then(function (m) {
            if (gone || !m || typeof m.SimPauseChange !== "function")
                return;
            game = m;
            greet();
            follow();
        }, function () { return null; });

        var part = {
            note: function (now) {
                return note && now < note.until ? "The session is still " + (note.on ? "paused" : "running") + ". Try again in a few seconds." : null;
            }
        };
        current = part;

        return function () {
            if (game && fromRoom && on)
                set(false);
            var state = store.get();
            if (held && (asking || mine(roomPause(state), state.live)))
                act.pause({ on: false });
            gone = true;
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
        model: { roomPause: roomPause, greeting: greeting }
    };
});
