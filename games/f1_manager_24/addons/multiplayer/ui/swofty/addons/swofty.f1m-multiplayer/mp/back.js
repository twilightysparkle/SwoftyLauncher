// The host's game opened an older day than the room's: the game's own message box asks which day the room goes on from,
// and asks once more before anybody loses days. After going back, one of the game's buttons between the page title and
// Continue takes the room to the later day again, until the next day passes.
define(["./kit", "./without", "./place"], function (Kit, Without, Place) {
    "use strict";

    var INPUT = "common/core/Input";
    var INPUT_TYPES = "common/core/InputTypes";
    var ICON = "common/components/InputIcon";
    var BOX = "project/modules/dialogsModule/components/HorizontalDialogBox";
    var MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    var OPEN_MS = 1500;
    // A question that can't be seen must not keep the game's buttons. The way back to it stays.
    var ASK_MS = 60000;
    var SAID_MS = 8000;

    function dayLabel(date) {
        var m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(String(date || ""));
        return m ? Number(m[3]) + " " + MONTHS[Number(m[2]) - 1] + " " + m[1] : String(date || "");
    }

    function dayCount(n) {
        return n + (n === 1 ? " day" : " days");
    }

    // What the host can choose now: { key, older } or { key, undo }, or null.
    function pick(state) {
        var live = state && state.room && state.live;
        var me = live ? (live.members || []).filter(function (m) { return m.id === live.me; })[0] : null;
        if (!me || !me.host || live.race)
            return null;
        if (live.older && live.older.date && live.older.room_date)
            return { key: live.older.date + " " + live.older.room_date, older: live.older };
        return live.undo_back ? { key: "undo " + live.undo_back, undo: live.undo_back } : null;
    }

    // The button's words and the question. `again`: the host chose to go back and is asked once more.
    function wording(choice, again) {
        var o = choice.older;
        if (!o)
            return {
                label: "Return to " + dayLabel(choice.undo), title: "Return to " + dayLabel(choice.undo) + "?",
                text: "The room gets its later career back and goes on from " + dayLabel(choice.undo) + ". This works until the next day passes.",
                answers: [{ label: "Return to " + dayLabel(choice.undo), act: "undo_back" }, { label: "Cancel" }]
            };
        if (again)
            return {
                label: "Choose the room's day", title: "Go back to " + dayLabel(o.date) + "?",
                text: "Everyone loses " + dayCount(o.days) + ".",
                answers: [{ label: "Keep " + dayLabel(o.room_date), act: "keep_day" }, { label: "Go back", act: "go_back" }]
            };
        return {
            label: "Choose the room's day", title: "Your game opened an older day",
            text: "Your game is on " + dayLabel(o.date) + ". The room is on " + dayLabel(o.room_date) + ". Which day do you go on from?",
            answers: [{ label: "Open " + dayLabel(o.room_date), act: "keep_day" }, { label: "Go back to " + dayLabel(o.date), again: true }]
        };
    }

    function isPress(e) {
        return !e.button || typeof e.button.isPressed !== "function" || e.button.isPressed();
    }

    function mount(std, store, act) {
        if (!std.screen || std.screen.view !== "TeamManagement" || !act || typeof act.day !== "function")
            return function () { };
        var h = Kit.h;
        var release = Kit.use(std);
        var gone = false;
        var undo = [];
        var names = null;
        var icon = null;
        var box = false;
        var choice = null;
        var again = false;
        var asking = false;
        var busy = false;
        var said = null;
        var held = null;
        var words = null;
        var way = null;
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

        function close() {
            clear("ask");
            if (way)
                way.remove();
            way = null;
            asking = again = false;
        }

        function ask(second) {
            if (busy || !choice)
                return;
            said = null;
            again = !!second;
            asking = true;
            if (!way && !names && std.wayOut)
                way = std.wayOut(function () { return asking; }, function () { close(); draw(); });
            later("ask", ASK_MS, close);
            draw();
        }

        // Never over the question about going on without a player.
        function open() {
            later("open", OPEN_MS, function () {
                if (Without && Without.isAsking && Without.isAsking())
                    open();
                else
                    ask(false);
            });
        }

        function answer(a) {
            if (busy || !choice)
                return;
            if (a.again)
                return ask(true);
            close();
            if (!a.act)
                return draw();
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
            Promise.resolve(act.day({ how: a.act })).then(done, function () { done(null); });
        }

        function Choice(props) {
            // The box keeps its words while it closes.
            if (props.words)
                words = props.words;
            if (!words)
                return h("div", null);
            return h("div", { className: "f1m-back" },
                !props.button ? null : h("div", { key: "do", className: "f1m-back-do" },
                    icon && names ? h(icon, { rootClassName: "f1m-back-key", inputName: names.Thumb_Right_Press }) : null,
                    h(Kit.Button, { label: props.said || words.label, disabled: props.busy || !!props.said, onSelect: function () { ask(false); } })),
                h(Kit.MessageBox, { key: "box", show: props.asking, title: words.title, text: words.text,
                    buttons: words.answers.map(function (a) { return { label: a.label, onSelect: function () { answer(a); } }; }) }));
        }

        var ui = std.ui.mount("screen.top", Choice, { words: null, button: false, asking: false, busy: false, said: null }, { live: false });

        function visible() {
            return box && !!choice && !(std.menu && std.menu.isOpen);
        }

        // The way on without a player comes first: both stand in the same place and have the same key.
        function button() {
            return visible() && !asking && !Place.opened() && !(Without && Without.isUp && Without.isUp());
        }

        function draw() {
            if (!gone)
                ui.update({ words: visible() ? wording(choice, again) : null, button: button(), asking: asking && visible(), busy: busy, said: said });
        }

        function onInput(e) {
            if (!e || !names)
                return false;
            if (e.inputName === held && !isPress(e)) {
                held = null;
                return true;
            }
            if (!button() || busy || said || e.inputName !== names.Thumb_Right_Press || !isPress(e))
                return false;
            held = e.inputName;
            ask(false);
            return true;
        }

        function take(next) {
            if (next && choice && next.key === choice.key) {
                choice = next;
                return draw();
            }
            clear("open");
            clear("said");
            said = null;
            close();
            choice = next;
            if (next && next.older)
                open();
            draw();
        }

        undo.push(store.watch(pick, take, { now: true }));
        if (std.events && std.events.on) {
            var poll = std.events.on("poll", function () { if (choice) draw(); });
            undo.push(function () { poll.remove(); });
        }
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
        }).then(null, function (e) { std.log.warn("the room's day: no controller button: " + ((e && e.message) || e)); });

        return function () {
            gone = true;
            close();
            Object.keys(timers).forEach(clear);
            undo.splice(0).forEach(function (f) { f(); });
            ui.remove();
            release();
        };
    }

    return { id: "back", model: { pick: pick, wording: wording, dayLabel: dayLabel }, mount: mount };
});
