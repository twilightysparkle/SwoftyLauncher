// Tells the last player a day waits for, once for that day, that everyone else is ready: the game's own notification with
// its own sound. It keeps quiet while they type or have something open, and when the day goes on by itself anyway.
define(["./days", "./native", "./note"], function (Days, Native, Note) {
    "use strict";

    var SERVICE = "project/utils/NotificationsService";
    var INPUT = "common/core/Input";
    var WAIT_MS = 20000;
    var LOOK_MS = 1000;
    // Who has just closed something may be about to press Continue.
    var CLOSED_MS = 5000;
    var SHOW_MS = 5000;
    var YELLOW = 0;
    var TITLE = "Everyone is waiting for you";
    var ICON = "img/icons/timer.svg";

    // Kept here and not in a mount, which goes with every load of the career.
    var told = null;

    // The room's day that waits for nobody but this player, or null.
    function due(state) {
        var view = Days.model.select(state);
        var day = view && view.day;
        if (!day || !day.date || day.advancing || day.entering || day.auto || view.racing || view.silent || view.link !== "live" || view.hostLeft || view.notLive || view.loading ||
            view.blocked || view.paused)
            return null;
        var me = Days.model.person(view, view.me);
        if (!me || me.spectator || me.ready || me.blocked || me.career === "loading" || day.waiting.indexOf(me.id) < 0 || Days.model.missing(view).length)
            return null;
        var others = view.members.some(function (m) { return m.id !== me.id && !m.spectator && m.connected && m.ready; });
        return others ? String((state.room && state.room.code) || "") + " " + day.date : null;
    }

    function mount(std, store) {
        if (!std.screen || std.screen.view !== "TeamManagement" || !std.game || typeof std.game.require !== "function")
            return function () { };
        var service = null;
        var input = null;
        var gone = false;
        var day = null;
        var since = 0;
        var busyAt = -Infinity;
        var timer = null;

        function writing() {
            var el = document.activeElement;
            return !!(input && input.isTextInputOccurring && input.isTextInputOccurring()) || (!!el && /^(?:input|textarea)$/i.test(String(el.tagName || "")));
        }

        function look() {
            timer = null;
            if (gone || !service || !day || told === day)
                return;
            var now = Date.now();
            if (writing() || (std.menu && std.menu.isOpen) || Native.covered())
                busyAt = now;
            var left = Math.max(since + WAIT_MS, busyAt + CLOSED_MS) - now;
            if (left > 0) {
                timer = setTimeout(look, LOOK_MS);
                return;
            }
            told = day;
            try {
                service.show(Note.title(TITLE, true), YELLOW, ICON, undefined, Note.description(std, ""), { duration: SHOW_MS });
                std.log.info("nudge: the room waits for this player alone");
            }
            catch (e) {
                std.log.warn("nudge: the game's notification failed", e);
            }
        }

        function changed(next) {
            if (gone || next === day)
                return;
            day = next;
            since = Date.now();
            clearTimeout(timer);
            look();
        }

        var unwatch = store.watch(due, changed);
        Promise.all([SERVICE, INPUT].map(function (id) {
            return std.game.require(id).then(null, function () { return null; });
        })).then(function (m) {
            if (gone || !m[0] || typeof m[0].show !== "function")
                return;
            service = m[0];
            input = m[1];
            changed(due(store.get()));
            if (!timer)
                look();
        });

        return function () {
            gone = true;
            clearTimeout(timer);
            if (typeof unwatch === "function")
                unwatch();
        };
    }

    return { id: "nudge", mount: mount, model: { due: due, WAIT_MS: WAIT_MS } };
});
