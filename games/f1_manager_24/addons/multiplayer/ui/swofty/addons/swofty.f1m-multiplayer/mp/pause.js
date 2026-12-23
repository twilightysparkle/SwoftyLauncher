// The room's pause in the game's own race: this player's pause button goes to the host's game as an order, and a pause or
// resume by any player is pressed here too, so the game's own button always shows how the room stands. It draws nothing.
// A room that knows no such pause (an older one) leaves the button as it is: it then pauses this game only.
define([], function () {
    "use strict";

    var EVENTS = "project/modules/raceWeekend/RaceWeekendEvents";
    // The layer of the player's own button. The game holds its menus and questions on others.
    var USER = 2;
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

        function follow() {
            if (gone || !game || waiting)
                return;
            var pause = roomPause(store.get());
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
            if (!ours && !gone && d && d.command === "pause" && d.args && d.args.layer === USER)
                pressed(!!d.args.value);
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

        var mine = {
            // The same as the game's own button.
            press: function (value) {
                if (game)
                    game.SimPauseChange(value, USER);
            },
            can: function () {
                var state = store.get();
                return !!game && !!roomPause(state) && !(meIn(state.live) || {}).spectator;
            },
            note: function (now) {
                return note && now < note.until ? "The session is still " + (note.on ? "paused" : "running") + ". Try again in a few seconds." : null;
            }
        };
        current = mine;

        return function () {
            if (game && fromRoom && on)
                set(false);
            gone = true;
            if (waiting)
                waiting.timer.remove();
            waiting = null;
            undo.splice(0).forEach(function (f) { f(); });
            if (current === mine)
                current = null;
        };
    }

    return {
        id: "pause", mount: mount,
        press: function (on) { if (current) current.press(on); },
        can: function () { return !!current && current.can(); },
        note: function (now) { return current ? current.note(now) : null; },
        model: { roomPause: roomPause, greeting: greeting }
    };
});
