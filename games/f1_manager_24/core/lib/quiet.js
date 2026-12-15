// The quit window: from a career's settle wait through QuitGame until the main menu is back, nothing of the core's
// polls the game's data or hub model, because the game's own tick-driven handlers run against a database that is
// closing or already unloaded. Every poller asks `gate(name)` before it reads: while a hold is on it gets true and
// skips that round (and logs "paused <name>" once), the first round after the hold ends logs "resumed <name>". A hold
// that nobody releases ends by itself after HOLD_CAP_MS, so a missed main menu event cannot freeze the polls.
define(["require", "exports", "./log"], function (require, exports, log) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    const HOLD_CAP_MS = 90000;

    const holds = new Map();
    const paused = new Set();

    function expire() {
        const now = Date.now();
        for (const [name, hold] of Array.from(holds)) {
            if (now > hold.until) {
                holds.delete(name);
                log.core.warn("quit window: " + name + " was never released, ending it after " + hold.ms + " ms");
            }
        }
    }

    function hold(name, ms) {
        const cap = ms > 0 ? ms : HOLD_CAP_MS;
        holds.set(name, { until: Date.now() + cap, ms: cap });
        log.core.info("quit window: open (" + name + "), the polls that read game data stop");
    }

    function release(name) {
        if (holds.delete(name))
            log.core.info("quit window: closed (" + name + "), the polls resume");
    }

    function held() {
        expire();
        return holds.size > 0;
    }

    function gate(poller) {
        if (held()) {
            if (!paused.has(poller)) {
                paused.add(poller);
                log.core.info("quit window: paused " + poller);
            }
            return true;
        }
        if (paused.delete(poller))
            log.core.info("quit window: resumed " + poller);
        return false;
    }

    exports.hold = hold;
    exports.release = release;
    exports.held = held;
    exports.gate = gate;
});
