// Shared animation and sound for the room's interface. CSS in motion.css does the moving; this file starts it, ends it
// with a timer and cleans up. Nothing here loops, and nothing here throws into the caller's screen.
define([], function () {
    "use strict";

    var P = "f1m-mo-";
    var PAD = 40;          // the class outlives its animation by this much, so a late frame never cuts it short
    var STEP = 40;         // delay between items of a list, the game's own ItemAnimator step
    var MAX_ORDER = 11;
    var MAX_RUNS = 24;     // more than this at once and the rest jump to their end
    var MAX_SWEEPS = 4;
    var FRAME = 33;        // a counting number is written at most 30 times a second
    var SOUND_GAP = 400;
    var SOFT = 120;

    var SWEEPS = { band: 520, line: 420, wide: 900 };

    // limit: what one call may cost. ms from the call to the last cleanup without a list delay, elements added to the
    // page, timers alive at once. sound: action, component, outcome as the game's own screens send them.
    var KINDS = {
        rise: { cls: "rise", ms: 240, limit: { ms: 300, elements: 0, timers: 1 } },
        drop: { cls: "drop", ms: 240, limit: { ms: 300, elements: 0, timers: 1 } },
        left: { cls: "left", ms: 260, limit: { ms: 320, elements: 0, timers: 1 } },
        right: { cls: "right", ms: 260, limit: { ms: 320, elements: 0, timers: 1 } },
        fade: { cls: "fade", ms: 180, limit: { ms: 240, elements: 0, timers: 1 } },
        pulse: { cls: "pulse", ms: 450, limit: { ms: 500, elements: 0, timers: 1 } },
        join: { cls: "join", ms: 380, sweep: "band", sound: ["show_Toast", "toast", "blue"], limit: { ms: 600, elements: 2, timers: 2 } },
        ready: { cls: "ready", ms: 220, sweep: "line", sound: ["hold", "InputIcon", "confirm"], limit: { ms: 500, elements: 2, timers: 2 } },
        "all-ready": { cls: "all-ready", ms: 450, sweep: "wide", sound: ["show", "FanfareAnimatedArrows", "initiate"], limit: { ms: 1000, elements: 2, timers: 2 } },
        "order-sent": { cls: "sent", ms: 180, limit: { ms: 240, elements: 0, timers: 1 } },
        "order-confirmed": { cls: "confirmed", ms: 260, sweep: "line", sound: ["show_Toast", "toast", "green"], limit: { ms: 500, elements: 2, timers: 2 } },
        "order-refused": { cls: "refused", ms: 340, sound: ["show_Toast", "toast", "red"], limit: { ms: 400, elements: 0, timers: 1 } },
        finish: { cls: "finish", ms: 700, sweep: "wide", sound: ["show", "SessionEndNotification", "unroll"], limit: { ms: 1000, elements: 2, timers: 2 } },
        "connection-lost": { cls: "lost", ms: 900, sound: ["show_Toast", "toast", "yellow"], limit: { ms: 960, elements: 0, timers: 1 } },
        "connection-back": { cls: "back", ms: 420, sweep: "band", sound: ["show_Toast", "toast", "green"], limit: { ms: 600, elements: 2, timers: 2 } }
    };
    var LEAVES = {
        rise: { cls: "out-up", ms: 160 },
        drop: { cls: "out-down", ms: 160 },
        left: { cls: "out-left", ms: 180 },
        right: { cls: "out-right", ms: 180 },
        fade: { cls: "out-fade", ms: 140 }
    };
    var LEAVE_LIMIT = { ms: 240, elements: 0, timers: 1 };
    var SWAPS = {
        value: { out: "out-short", outMs: 90, into: "rise-short", inMs: 180, limit: { ms: 360, elements: 0, timers: 1 } },
        player: { out: "out-left", outMs: 180, into: "join", inMs: 380, sweep: "band", limit: { ms: 800, elements: 2, timers: 2 } }
    };
    var COUNT = { ms: 600, min: 200, max: 1200, limit: { ms: 1300, elements: 0, timers: 2 } };
    var ALIASES = {
        joined: "join", "player-join": "join", "player-joins": "join", "player-joined": "join",
        "everyone-ready": "all-ready",
        sent: "order-sent", confirmed: "order-confirmed", confirm: "order-confirmed", refused: "order-refused",
        finished: "finish", lost: "connection-lost", back: "connection-back", up: "rise", down: "drop"
    };

    var runs = [];
    var soundAt = {};
    var audio = null;
    var settings = { reduced: null, sound: true };

    function has(o, k) {
        return Object.prototype.hasOwnProperty.call(o, k);
    }

    function kindName(kind) {
        var k = String(kind || "rise").replace(/([a-z])([A-Z])/g, "$1-$2").replace(/[_\s]+/g, "-").toLowerCase();
        if (has(ALIASES, k))
            k = ALIASES[k];
        return has(KINDS, k) ? k : "rise";
    }

    function leaveName(kind) {
        var k = kindName(kind);
        if (has(LEAVES, k))
            return k;
        return k === "join" ? "left" : "fade";
    }

    function order(opts) {
        var n = Math.floor(Number(opts && opts.order) || 0);
        return n < 0 ? 0 : n > MAX_ORDER ? MAX_ORDER : n;
    }

    function colourOf(c) {
        return typeof c === "string" && /^(#[0-9a-f]{3,8}|rgba?\([\d.,\s%]+\)|var\(--[\w-]+\))$/i.test(c) ? c : null;
    }

    function ease(t) {
        return 1 - Math.pow(1 - t, 3);
    }

    function countAt(from, to, t) {
        return t >= 1 ? to : t <= 0 ? from : from + (to - from) * ease(t);
    }

    function now() {
        return typeof performance !== "undefined" && performance.now ? performance.now() : Date.now();
    }

    function add(el, name) {
        if (el.classList) el.classList.add(P + name);
    }

    function drop(el, name) {
        if (el.classList) el.classList.remove(P + name);
    }

    function handle(promise, stop) {
        promise.stop = stop;
        return promise;
    }

    function settled(value) {
        return handle(Promise.resolve(value), function () {});
    }

    function guard(fn) {
        try {
            return fn();
        }
        catch (e) {
            try { console.log("[f1m motion] " + (e && e.stack || e)); }
            catch (_) { }
            return settled(false);
        }
    }

    function find(el, slot) {
        for (var i = 0; i < runs.length; i++)
            if (runs[i].el === el && runs[i].slot === slot) return runs[i];
        return null;
    }

    // One run per element and slot. finish(ran) is called exactly once: ran is false when it was stopped or skipped.
    function begin(el, slot, ms, start, finish) {
        var old = find(el, slot);
        if (old) old.end(false);
        var run = { el: el, slot: slot, key: null, timer: null, over: false, promise: null, end: null };
        var resolve;
        var promise = new Promise(function (r) { resolve = r; });
        run.end = function (ran) {
            if (run.over) return;
            run.over = true;
            if (run.timer !== null) clearTimeout(run.timer);
            run.timer = null;
            var at = runs.indexOf(run);
            if (at >= 0) runs.splice(at, 1);
            guard(function () { finish(ran); });
            run.el = null;
            resolve(ran);
        };
        run.promise = handle(promise, function () { run.end(false); });
        if (runs.length >= MAX_RUNS) {
            run.end(false);
            return run;
        }
        runs.push(run);
        run.timer = setTimeout(function () { run.end(true); }, ms + PAD);
        try {
            start(run);
        }
        catch (e) {
            run.end(false);
            throw e;
        }
        return run;
    }

    function animate(el, cls, ms, opts, after) {
        var n = order(opts);
        var key = cls + ":" + n;
        var live = find(el, "main");
        if (live && live.key === key) return live.promise;
        var run = begin(el, "main", ms + n * STEP, function () {
            drop(el, "gone");
            if (n) add(el, "d" + n);
            add(el, cls);
        }, function (ran) {
            drop(el, cls);
            if (n) drop(el, "d" + n);
            if (after) after(ran);
        });
        run.key = key;
        return run.promise;
    }

    function both(a, b) {
        if (!b) return a;
        return handle(Promise.all([a, b]).then(function (r) { return r[0] && r[1]; }), function () {
            a.stop();
            b.stop();
        });
    }

    function reduced(value) {
        if (value !== undefined)
            settings.reduced = value === null ? null : !!value;
        if (settings.reduced !== null) return settings.reduced;
        try {
            return typeof window !== "undefined" && !!window.matchMedia && !!window.matchMedia("(prefers-reduced-motion: reduce)").matches;
        }
        catch (e) {
            return false;
        }
    }

    function sound(kind) {
        var k = KINDS[kindName(kind)];
        if (!k.sound || !settings.sound || !audio) return false;
        var id = k.sound.join("/");
        var t = now();
        if (soundAt[id] !== undefined && t - soundAt[id] < SOUND_GAP) return false;
        soundAt[id] = t;
        try {
            var a = audio();
            if (!a || !a.sendEvent) return false;
            a.sendEvent(k.sound[0], k.sound[1], k.sound[2]);
            return true;
        }
        catch (e) {
            return false;
        }
    }

    function sweep(el, opts) {
        return guard(function () {
            var o = typeof opts === "string" ? { colour: opts } : opts || {};
            var form = has(SWEEPS, o.form) ? o.form : "band";
            if (!el || !el.appendChild || reduced()) return settled(false);
            var live = runs.filter(function (r) { return r.slot === "sweep" && r.el !== el; }).length;
            if (live >= MAX_SWEEPS) return settled(false);
            var box = null;
            var host = false;
            return begin(el, "sweep", SWEEPS[form], function () {
                var place = typeof getComputedStyle === "function" ? getComputedStyle(el).position : "";
                host = !place || place === "static";
                if (host) add(el, "host");
                box = document.createElement("div");
                box.className = P + "sweep " + P + "sweep-" + form;
                var bar = document.createElement("div");
                bar.className = P + "bar";
                var c = colourOf(o.colour || o.color);
                if (c) bar.style.backgroundColor = c;
                box.appendChild(bar);
                el.appendChild(box);
            }, function () {
                if (box && box.parentNode) box.parentNode.removeChild(box);
                box = null;
                if (host) drop(el, "host");
            }).promise;
        });
    }

    function enter(el, kind, opts) {
        return guard(function () {
            if (!el || !el.classList) return settled(false);
            var o = opts || {};
            var k = KINDS[kindName(kind)];
            if (o.sound !== false) sound(kind);
            if (reduced()) return animate(el, "soft", SOFT, null);
            var live = find(el, "main");
            if (live && live.key === k.cls + ":" + order(o)) return live.promise;
            var main = animate(el, k.cls, k.ms, o);
            return both(main, k.sweep && o.sweep !== false ? sweep(el, { form: k.sweep, colour: o.colour || o.color }) : null);
        });
    }

    // The element stays hidden when its animation is over, until its owner removes it, enters it again or stops it.
    function leave(el, kind, opts) {
        return guard(function () {
            if (!el || !el.classList) return settled(false);
            var o = opts || {};
            var k = reduced() ? { cls: "out-fade", ms: LEAVES.fade.ms } : LEAVES[leaveName(kind)];
            return animate(el, k.cls, k.ms, o, function (ran) {
                if (ran) add(el, "gone");
                if (o.remove && el.parentNode) el.parentNode.removeChild(el);
            });
        });
    }

    function setText(el, text) {
        var kids = el.childNodes || [];
        for (var i = 0; i < kids.length; i++) {
            if (kids[i].nodeType === 3) {
                if (kids[i].nodeValue !== text) kids[i].nodeValue = text;
                return;
            }
        }
        el.insertBefore(document.createTextNode(text), el.firstChild || null);
    }

    // next: the new text, a function that makes the change, or nothing when it is already on screen. The change is
    // always made, also when the animation is stopped, skipped or its element is gone.
    function swap(el, next, opts) {
        var o = opts || {};
        var made = false;
        function change() {
            if (made) return;
            made = true;
            if (typeof next === "function") guard(next);
            else if (next !== undefined && next !== null && el) guard(function () { setText(el, String(next)); });
        }
        return guard(function () {
            var s = has(SWAPS, o.kind) ? SWAPS[o.kind] : SWAPS.value;
            if (!el || !el.classList) {
                change();
                return settled(false);
            }
            if (reduced()) {
                change();
                return animate(el, "soft", SOFT, null);
            }
            var second = null;
            var stopped = false;
            function into() {
                var main = animate(el, s.into, s.inMs, null);
                second = both(main, s.sweep ? sweep(el, { form: s.sweep, colour: o.colour || o.color }) : null);
                return second;
            }
            if (next === undefined || next === null) return into();
            var first = begin(el, "main", s.outMs - PAD, function () {
                drop(el, "gone");
                add(el, s.out);
            }, function (ran) {
                change();
                drop(el, s.out);
                if (ran && !stopped) into();
            });
            return handle(first.promise.then(function (ran) { return ran && second ? second : false; }), function () {
                stopped = true;
                first.end(false);
                if (second) second.stop();
            });
        });
    }

    function count(el, to, opts) {
        return guard(function () {
            var o = opts || {};
            var end = Number(to);
            if (!el || !el.insertBefore) return settled(false);
            function show(n) {
                var text;
                try { text = String(o.format ? o.format(n) : n.toFixed(o.decimals || 0)); }
                catch (e) { text = String(n); }
                setText(el, text);
            }
            if (to === null || to === undefined || !isFinite(end)) return settled(false);
            var from = o.from === undefined || o.from === null ? parseFloat(el.textContent) : Number(o.from);
            var ms = Math.max(COUNT.min, Math.min(COUNT.max, Number(o.ms) || COUNT.ms));
            if (!isFinite(from) || from === end || reduced() || typeof requestAnimationFrame !== "function") {
                var old = find(el, "count");
                if (old) old.end(false);
                show(end);
                return settled(true);
            }
            var frame = null;
            return begin(el, "count", ms, function (run) {
                var began = now();
                var wrote = began;
                show(from);
                function tick() {
                    frame = null;
                    if (run.over) return;
                    if (el.isConnected === false) return run.end(false);
                    var t = now();
                    if (t - began >= ms) return run.end(true);
                    if (t - wrote >= FRAME) {
                        wrote = t;
                        show(countAt(from, end, (t - began) / ms));
                    }
                    frame = requestAnimationFrame(tick);
                }
                frame = requestAnimationFrame(tick);
            }, function () {
                if (frame !== null && typeof cancelAnimationFrame === "function") cancelAnimationFrame(frame);
                frame = null;
                show(end);
            }).promise;
        });
    }

    function within(el, root) {
        for (var n = el; n; n = n.parentNode)
            if (n === root) return true;
        return false;
    }

    // Everything on the element and inside it jumps to its end; without an element, everything does.
    function stop(el) {
        guard(function () {
            runs.slice().forEach(function (r) {
                if (!r.over && (!el || within(r.el, el))) r.end(false);
            });
            if (el && el.classList) drop(el, "gone");
        });
    }

    // Called once by main.js. Finds the game's sound module; the returned function ends everything.
    function use(std, opts) {
        var o = opts || {};
        settings.sound = o.sound !== false;
        settings.reduced = typeof o.reduced === "boolean" ? o.reduced : null;
        audio = function () {
            return std && std.game && std.game.peek ? std.game.peek("common/core/Audio") : null;
        };
        return function () {
            stop();
            audio = null;
            soundAt = {};
        };
    }

    return {
        id: "motion",
        model: {
            KINDS: KINDS, LEAVES: LEAVES, SWAPS: SWAPS, SWEEPS: SWEEPS, COUNT: COUNT, LEAVE_LIMIT: LEAVE_LIMIT,
            MAX_RUNS: MAX_RUNS, MAX_SWEEPS: MAX_SWEEPS, STEP: STEP, MAX_ORDER: MAX_ORDER, SOFT: SOFT,
            kindName: kindName, leaveName: leaveName, colourOf: colourOf, countAt: countAt
        },
        use: use,
        mount: function (std) { return use(std); },
        enter: enter,
        play: enter,
        leave: leave,
        swap: swap,
        count: count,
        sweep: sweep,
        sound: sound,
        stop: stop,
        reduced: reduced,
        active: function () { return runs.length; }
    };
});
