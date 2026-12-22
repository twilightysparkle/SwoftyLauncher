// The host's way on without a player the room waits for: one of the game's buttons between the page title and Continue,
// and the game's own message box that asks once more. The only place that offers this. Without that box there is no button.
define(["./kit", "./race"], function (Kit, Race) {
    "use strict";

    var INPUT = "common/core/Input";
    var INPUT_TYPES = "common/core/InputTypes";
    var ICON = "common/components/InputIcon";
    var BOX = "project/modules/DialogsModule/components/HorizontalDialogBox";
    var NAME_MAX = 20;
    // The connection line needs its time first. A question nobody answers goes away, also one that can't be seen.
    var SHOW_MS = 4000;
    var ASK_MS = 20000;
    var SAID_MS = 8000;

    function list(v) {
        return Array.isArray(v) ? v : [];
    }

    function short(name) {
        return name.length > NAME_MAX ? name.slice(0, NAME_MAX - 1).trim() + "…" : name;
    }

    // Who the host can go on without right now: { why, ids, names, away }, or null. A session start comes first, because
    // the room then takes the answer for that start only, also while it is paused.
    function waitsFor(state) {
        var live = state && state.live;
        var members = list(live && live.members);
        var byId = function (id) { return members.filter(function (m) { return m.id === id; })[0] || null; };
        var me = live ? byId(live.me) : null;
        if (!me || !me.host || live.host_left || live.not_live)
            return null;
        if (state.link && (state.link.state === "closed" || state.link.state === "down"))
            return null;
        var gate = live.race && live.race.gate;
        var day = live.day;
        var why = gate ? "start" : live.paused ? "paused" : "day";
        var ids = gate ? list(gate.can_start_without) : live.paused ? [live.paused.member]
            : day && day.can_advance_without && !day.advancing ? list(day.waiting_for) : [];
        // A paused player isn't in the room's list for the start, but the start waits for them too: one answer covers both.
        if (gate && ids.length && live.paused && ids.indexOf(live.paused.member) < 0)
            ids = ids.concat([live.paused.member]);
        ids = ids.filter(function (id) { var m = byId(id); return id && id !== live.me && !(m && m.spectator); });
        if (!ids.length)
            return null;
        return {
            why: why, ids: ids, reason: gate && typeof gate.why === "string" ? gate.why.replace(/\.$/, "") : "",
            names: ids.map(function (id) { var m = byId(id); return String((m && m.name) || (why === "paused" && live.paused.name) || "a player"); }),
            away: ids.every(function (id) { var m = byId(id); return !!m && m.connected === false; })
        };
    }

    function wording(w) {
        var one = w.names.length === 1;
        var who = one ? short(w.names[0]) : w.names.length + " players";
        var all = one ? w.names[0] : w.names.slice(0, -1).join(", ") + " and " + w.names[w.names.length - 1];
        var label = (w.why === "start" ? "Start without " : "Go on without ") + who;
        var state = w.reason ? w.reason + "." : all + (w.away ? one ? " is away." : " are away." : one ? " isn't ready yet." : " aren't ready yet.");
        return {
            label: label, title: label + "?",
            text: w.why === "paused" ? all + " stays in the room, but misses everything until their game works again."
                : state + (w.why === "start" ? " The session starts without them." : " The day moves on without them.")
        };
    }

    function isPress(e) {
        return !e.button || typeof e.button.isPressed !== "function" || e.button.isPressed();
    }

    function mount(std, store, act) {
        var screen = std.screen;
        if (!screen || screen.view === "Frontend" || !act || typeof act.advance !== "function")
            return function () { };
        var h = Kit.h;
        var release = Kit.use(std);
        var gone = false;
        var undo = [];
        var names = null;
        var icon = null;
        var box = false;
        var player = null;
        var shown = false;
        var asking = false;
        var busy = false;
        var said = null;
        var held = null;
        var last = null;
        var timers = {};

        function clear(name) {
            clearTimeout(timers[name]);
            delete timers[name];
        }

        function later(name, ms, fn) {
            clear(name);
            timers[name] = setTimeout(function () {
                delete timers[name];
                fn();
                draw();
            }, ms);
        }

        function ask() {
            if (busy)
                return;
            said = null;
            asking = true;
            later("ask", ASK_MS, function () { asking = false; });
            draw();
        }

        function wait() {
            clear("ask");
            asking = false;
            draw();
        }

        function go() {
            if (busy || !player)
                return;
            clear("ask");
            asking = false;
            busy = true;
            draw();
            var done = function (r) {
                if (gone)
                    return;
                busy = false;
                if (!r || !r.ok) {
                    said = String((r && r.reason) || "The room didn't take it. Try again.");
                    later("said", SAID_MS, function () { said = null; });
                }
                draw();
            };
            Promise.resolve(act.advance({ without: player.ids.slice() })).then(done, function () { done(null); });
        }

        function Way(props) {
            // The box stays while it closes, so it keeps the words it was opened with.
            if (props.waits)
                last = wording(props.waits);
            // One outer element from the first draw on: the core takes a mount down by it, with an open box in it too.
            if (!last)
                return h("div", null);
            var words = last;
            return h("div", { className: Kit.cls("f1m-without", props.low && "f1m-without-low") },
                !props.waits ? null : h("div", { key: "do", className: "f1m-without-do" },
                    icon && names ? h(icon, { rootClassName: "f1m-without-key", inputName: names.Thumb_Right_Press }) : null,
                    h(Kit.Button, { label: props.said || words.label, disabled: props.busy || !!props.said, onSelect: ask })),
                h(Kit.MessageBox, { key: "box", show: props.asking, title: words.title, text: words.text, buttons: [{ label: words.label, onSelect: go }, { label: "Wait", onSelect: wait }] }));
        }

        var ui = std.ui.mount("screen.top", Way, { waits: null, asking: false, busy: false, said: null, low: false }, { live: false });

        function visible() {
            return shown && box && !!player && !(std.menu && std.menu.isOpen)
                && !(Race && Race.isOpen && Race.isOpen());
        }

        function draw() {
            if (!gone)
                ui.update({ waits: visible() ? player : null, asking: asking && visible(), busy: busy, said: said, low: std.screen.current === "weekend" });
        }

        // The right stick opens the question. The game's message box then takes every button itself.
        function onInput(e) {
            if (!e || !names)
                return false;
            // The release belongs to the press that was taken.
            if (e.inputName === held && !isPress(e)) {
                held = null;
                return true;
            }
            if (!visible() || busy || asking || said || e.inputName !== names.Thumb_Right_Press || !isPress(e))
                return false;
            held = e.inputName;
            ask();
            return true;
        }

        function take(next) {
            if (next && player && next.why === player.why && next.ids.join() === player.ids.join()) {
                player = next;
                return draw();
            }
            ["show", "ask", "said"].forEach(clear);
            player = next;
            shown = asking = false;
            said = null;
            if (next)
                later("show", SHOW_MS, function () { shown = true; });
            draw();
        }

        undo.push(store.watch(waitsFor, take, { now: true }));
        if (std.events && std.events.on) {
            var poll = std.events.on("poll", function () { if (player) draw(); });
            undo.push(function () { poll.remove(); });
        }
        if (std.wayOut)
            std.wayOut(function () { return asking && !names; }, wait);
        std.game.require(BOX).then(function (m) {
            box = !!(m && m.ModalHorizontalDialogBox);
            draw();
        }, function () { return null; });
        Promise.all([INPUT, INPUT_TYPES, ICON].map(function (id) {
            return std.game.require(id).then(null, function () { return null; });
        })).then(function (m) {
            var signal = m[0] && m[0].onShouldBlockInput;
            if (gone || !signal || !m[1] || !m[1].InputName)
                return;
            names = m[1].InputName;
            icon = (m[2] && m[2].ControllerExclusiveInputIcon) || null;
            signal.add(onInput);
            undo.push(function () { signal.remove(onInput); });
            draw();
        }).then(null, function (e) { std.log.warn("go on without a player: no controller button: " + ((e && e.message) || e)); });

        return function () {
            gone = true;
            Object.keys(timers).forEach(clear);
            undo.splice(0).forEach(function (f) { f(); });
            ui.remove();
            release();
        };
    }

    return { id: "without", model: { waitsFor: waitsFor, wording: wording }, mount: mount };
});
