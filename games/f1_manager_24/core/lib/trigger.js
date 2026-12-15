// The game's engine.trigger, which every event the UI sends the game's C++ goes through. The core wraps it once per
// view: a filter sees an event first and can keep it from the game, a watcher sees it after it went out, and send()
// gives the game an event past the filters (a kept event sent later).
define(["require", "exports", "./log"], function (require, exports, log) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    const TRIES = 60;
    const TRY_MS = 1000;
    const filters = [];
    const watchers = [];
    const waiting = [];
    let original = null;
    let hooked = false;
    let trying = false;

    function engine() {
        return typeof window !== "undefined" ? window.engine : null;
    }

    function run(list, args, what, keeps) {
        for (const l of list.slice()) {
            try {
                if (l.fn(args) === true && keeps)
                    return true;
            }
            catch (e) {
                log.core.error(what + " failed", e);
            }
        }
        return false;
    }

    function wrap() {
        if (hooked)
            return true;
        const e = engine();
        if (!e || typeof e.trigger !== "function")
            return false;
        const before = e.trigger;
        const wrapped = function () {
            if (run(filters, arguments, "a filter of " + arguments[0], true))
                return undefined;
            const result = before.apply(this, arguments);
            run(watchers, arguments, "watching " + arguments[0], false);
            return result;
        };
        try {
            e.trigger = wrapped;
        }
        catch (err) {
            log.core.warn("can't watch the game's events: engine.trigger is read-only");
            return false;
        }
        if (e.trigger !== wrapped)
            return false;
        original = before;
        hooked = true;
        return true;
    }

    function ensure(what) {
        if (wrap()) {
            waiting.length = 0;
            return;
        }
        if (waiting.indexOf(what) < 0)
            waiting.push(what);
        if (trying)
            return;
        trying = true;
        let tries = 0;
        const again = () => {
            if (wrap()) {
                trying = false;
                waiting.length = 0;
                return;
            }
            if (++tries < TRIES)
                return setTimeout(again, TRY_MS);
            trying = false;
            log.core.warn("can't watch " + waiting.join(" or ") + ": the page has no engine.trigger");
        };
        setTimeout(again, TRY_MS);
    }

    function add(list, fn, what) {
        const entry = { fn };
        list.push(entry);
        ensure(what);
        return {
            remove() {
                const i = list.indexOf(entry);
                if (i >= 0)
                    list.splice(i, 1);
            },
        };
    }

    function send(args) {
        const e = engine();
        const fn = original || (e && e.trigger);
        if (typeof fn !== "function")
            return false;
        fn.apply(e, Array.prototype.slice.call(args));
        return true;
    }

    exports.filter = (fn, what) => add(filters, fn, what);
    exports.watch = (fn, what) => add(watchers, fn, what);
    exports.send = send;
    exports.hooked = () => hooked;
});
