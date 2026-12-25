// The host's race stands before its lights until each guest's game has loaded it. The game hides its own race screen there,
// so this panel says who the race waits for and for how long, and lets the host start it without them. It is also the only
// way on for a race that stands there after that.
define(["./kit", "./words", "./pause"], function (Kit, Words, Pause) {
    "use strict";

    // G. The game itself has no use for it in a race.
    var KEY = 71;
    var LOOK_MS = 250;
    var SAID_MS = 8000;
    // The page lets a race go by itself first.
    var STANDS_MS = 2000;

    // What the host's race waits for now: { ids, title, label, joins, until }, or null. A paused room starts no race.
    // `stands`: it waits for nobody any more, and the game's own pause still holds it.
    function waitOf(state) {
        var live = state && state.live;
        var race = live && live.race;
        var me = live && (live.members || []).filter(function (m) { return m.id === live.me; })[0];
        if (me && me.host && Pause.model.stillPaused(state))
            return { stands: true, title: "The race is still paused", label: "Start the race" };
        if (!me || !me.host || !race || !race.lights || (race.pause && race.pause.on))
            return null;
        if (state.link && (state.link.state === "closed" || state.link.state === "down"))
            return null;
        var loading = Words.stillLoading(live);
        return loading ? {
            ids: loading.ids, title: loading.text, label: "Start without " + (loading.ids.length > 1 ? loading.ids.length + " players" : loading.names),
            joins: loading.ids.length > 1 ? "They join when their games have loaded." : loading.names + " joins when their game has loaded.",
            until: Number(race.lights.wait_until_ms) || 0
        } : null;
    }

    function timeText(until, now) {
        var left = Math.ceil((until - now) / 1000);
        if (until && left <= 0)
            return "The race starts now.";
        return (until ? "The race starts in " + left + " s at the latest. " : "") + "Press G to start it now.";
    }

    function typing() {
        var at = typeof document !== "undefined" && document.activeElement;
        return !!at && /^(?:INPUT|TEXTAREA)$/.test(String(at.tagName));
    }

    var up = null;

    function mount(std, store, act) {
        if (!std.screen || std.screen.view !== "RaceWeekend" || !act || typeof act.advance !== "function")
            return function () { };
        var h = Kit.h;
        var release = Kit.use(std);
        var gone = false;
        var wait = null;
        var standsAt = 0;
        var busy = false;
        var said = null;
        var saidTimer = null;
        var tick = null;
        var ui = null;
        var drawn = "null";

        function Panel(props) {
            return h("div", { className: "f1m-startwait" },
                h(Kit.InfoPanel, { className: "f1m-startwait-panel", title: props.title, text: props.text },
                    h("div", { className: "f1m-startwait-do" },
                        h(Kit.Button, { label: props.label, wide: true, disabled: props.busy, onSelect: start }))));
        }

        function draw() {
            var shown = wait && (!wait.stands || Date.now() - standsAt >= STANDS_MS);
            var words = wait && (wait.stands ? "Press G to start it now." : timeText(wait.until, Date.now()) + " " + wait.joins);
            var next = shown ? { title: wait.title, text: said || words, label: wait.label, busy: busy } : null;
            var text = JSON.stringify(next);
            if (text === drawn)
                return;
            drawn = text;
            if (ui && next)
                ui.update(next);
            else if (next)
                ui = std.ui.mount("raceweekend", Panel, next, { live: false });
            else if (ui) {
                ui.remove();
                ui = null;
            }
        }

        function refuse(text) {
            said = text;
            clearTimeout(saidTimer);
            saidTimer = setTimeout(function () { said = null; draw(); }, SAID_MS);
        }

        function start() {
            if (busy || !ui)
                return;
            if (wait.stands) {
                if (!Pause.endPause())
                    refuse("The game didn't take it. Try again.");
                return draw();
            }
            busy = true;
            draw();
            var done = function (r) {
                if (gone)
                    return;
                busy = false;
                if (!r || !r.ok)
                    refuse(String((r && r.reason) || "The room didn't take it. Try again."));
                draw();
            };
            Promise.resolve(act.advance({ without: wait.ids.slice() })).then(done, function () { done(null); });
        }

        function onKey(e) {
            if (!e || e.keyCode !== KEY || e.repeat || e.ctrlKey || e.altKey || e.metaKey || typing() || (std.menu && std.menu.isOpen))
                return;
            start();
        }

        function listen(on) {
            if (typeof window !== "undefined" && window.addEventListener)
                window[on ? "addEventListener" : "removeEventListener"]("keydown", onKey, true);
        }

        function take(next) {
            if (!wait !== !next) {
                listen(!!next);
                if (tick)
                    tick.remove();
                tick = next ? std.every(LOOK_MS, draw) : null;
            }
            if (!wait !== !next || (next && !next.stands !== !wait.stands)) {
                clearTimeout(saidTimer);
                said = null;
                standsAt = Date.now();
            }
            wait = next;
            draw();
        }

        var mine = up = function () { return !!wait; };
        var unwatch = store.watch(waitOf, take, { now: true });

        return function () {
            if (gone)
                return;
            take(null);
            gone = true;
            unwatch();
            release();
            if (up === mine)
                up = null;
        };
    }

    return { id: "startwait", isUp: function () { return !!up && up(); }, model: { waitOf: waitOf, timeText: timeText }, mount: mount };
});
