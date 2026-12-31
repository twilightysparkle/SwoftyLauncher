// The core's log: every line goes to the Gameface console with a `[swofty]` prefix, to a ring buffer the SWOFTY
// menu shows, and to the launcher's sink when the registry names one, one POST at a time through the core's loopback
// queue (lib/http.js).
define(["require", "exports", "./http"], function (require, exports, http) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    const LIMIT = 500;
    const FLUSH_MS = 250;
    const lines = [];
    const listeners = [];
    let sink = null;
    let pending = [];
    let flushTimer = 0;
    let flushing = false;
    // Lines for the native core's log, held while it isn't connected yet.
    const HELD = 100;
    let mirror = null;
    let held = [];

    function drain() {
        while (mirror && held.length && mirror(held[0]))
            held.shift();
    }

    function text(value) {
        if (typeof value === "string")
            return value;
        if (value instanceof Error)
            return value.stack || value.name + ": " + value.message;
        try {
            return JSON.stringify(value);
        }
        catch (e) {
            return String(value);
        }
    }

    function stamp(date) {
        const pad = (n, w) => String(n).padStart(w || 2, "0");
        return pad(date.getHours()) + ":" + pad(date.getMinutes()) + ":" + pad(date.getSeconds()) + "." + pad(date.getMilliseconds(), 3);
    }

    function write(level, tag, args) {
        const message = Array.prototype.map.call(args, text).join(" ");
        const line = { time: Date.now(), level, tag, message };
        lines.push(line);
        if (lines.length > LIMIT)
            lines.splice(0, lines.length - LIMIT);
        const shown = "[swofty] " + level.toUpperCase() + " " + tag + ": " + message;
        try {
            const out = level === "error" ? console.error : level === "warn" ? console.warn : console.log;
            out.call(console, shown);
        }
        catch (e) { }
        if (sink) {
            pending.push(stamp(new Date(line.time)) + " " + level.toUpperCase() + " " + tag + ": " + message);
            if (pending.length > LIMIT)
                pending.splice(0, pending.length - LIMIT);
            if (!flushTimer)
                flushTimer = setTimeout(flush, FLUSH_MS);
        }
        if (level !== "debug") {
            held.push(line);
            if (held.length > HELD)
                held.shift();
            drain();
        }
        for (const listener of listeners.slice()) {
            try {
                listener(line);
            }
            catch (e) { }
        }
    }

    function flush() {
        flushTimer = 0;
        if (!sink || !pending.length || flushing)
            return;
        const sent = pending.slice(-LIMIT);
        pending = [];
        flushing = true;
        const done = (err) => {
            flushing = false;
            if (err && err.dropped)
                pending = sent.concat(pending);
            if (pending.length && !flushTimer)
                flushTimer = setTimeout(flush, FLUSH_MS);
        };
        http.request("POST", sink, sent.join("\n") + "\n").then(() => done(null), done);
    }

    function flushNow(limitMs) {
        const end = Date.now() + (limitMs || 1500);
        return new Promise((resolve) => {
            const again = () => {
                if (flushTimer) {
                    clearTimeout(flushTimer);
                    flushTimer = 0;
                }
                if (!sink || (!pending.length && !flushing) || Date.now() > end) {
                    resolve();
                    return;
                }
                if (flushing) {
                    setTimeout(again, 50);
                    return;
                }
                const sent = pending.slice(-LIMIT);
                pending = [];
                flushing = true;
                http.request("POST", sink, sent.join("\n") + "\n").then(() => null, (err) => err).then((err) => {
                    flushing = false;
                    if (err && err.dropped) {
                        pending = sent.concat(pending);
                        setTimeout(again, 50);
                        return;
                    }
                    again();
                });
            };
            again();
        });
    }

    function scoped(tag) {
        return {
            info() { write("info", tag, arguments); },
            warn() { write("warn", tag, arguments); },
            error() { write("error", tag, arguments); },
            debug() { write("debug", tag, arguments); },
        };
    }

    exports.flush = flushNow;
    exports.scoped = scoped;
    exports.core = scoped("core");
    exports.lines = () => lines.slice();
    exports.onLine = (listener) => {
        listeners.push(listener);
        return { remove() { const i = listeners.indexOf(listener); if (i >= 0) listeners.splice(i, 1); } };
    };
    exports.setSink = (url) => {
        sink = typeof url === "string" && url ? url : null;
        if (sink && lines.length) {
            pending = lines.map((l) => stamp(new Date(l.time)) + " " + l.level.toUpperCase() + " " + l.tag + ": " + l.message);
            flush();
        }
    };
    // `send` takes a line and says whether it could.
    exports.setMirror = (send) => {
        mirror = send;
        drain();
    };
    exports.drain = drain;
    exports.format = (line) => stamp(new Date(line.time)) + " " + line.level.toUpperCase() + " " + line.tag + ": " + line.message;
});
