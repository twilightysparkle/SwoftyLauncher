import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const dir = path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer/mp");
const source = fs.readFileSync(path.join(dir, "motion.js"), "utf8");
const css = fs.readFileSync(path.join(dir, "motion.css"), "utf8");

class Node {
    constructor(world, nodeType, value) {
        this.world = world;
        this.nodeType = nodeType;
        this.nodeValue = value ?? null;
        this.childNodes = [];
        this.parentNode = null;
        this.style = {};
        this.names = new Set();
        this.classList = {
            add: (n) => { this.names.add(n); },
            remove: (n) => { this.names.delete(n); },
        };
    }
    set className(v) { this.names = new Set(v.split(" ").filter(Boolean)); }
    get firstChild() { return this.childNodes[0] ?? null; }
    get isConnected() { return this === this.world.body || !!this.parentNode?.isConnected; }
    get textContent() { return this.nodeType === 3 ? this.nodeValue : this.childNodes.map((c) => c.textContent).join(""); }
    insertBefore(child, before) {
        child.parentNode?.removeChild(child);
        const at = before ? this.childNodes.indexOf(before) : this.childNodes.length;
        this.childNodes.splice(at, 0, child);
        child.parentNode = this;
        return child;
    }
    appendChild(child) { return this.insertBefore(child, null); }
    removeChild(child) {
        const at = this.childNodes.indexOf(child);
        if (at < 0) throw new Error("not a child");
        this.childNodes.splice(at, 1);
        child.parentNode = null;
        return child;
    }
}

function world(over = {}) {
    const w = { t: 0, seq: 0, timers: new Map(), frames: new Map(), made: 0, sounds: [], position: "static", logs: [] };
    w.body = new Node(w, 1);
    const env = {
        define: (_d, f) => { w.M = f(); },
        console: { log: (m) => w.logs.push(m) },
        performance: { now: () => w.t },
        setTimeout: (fn, ms) => { w.timers.set(++w.seq, { fn, at: w.t + ms }); return w.seq; },
        clearTimeout: (id) => { w.timers.delete(id); },
        requestAnimationFrame: (fn) => { w.frames.set(++w.seq, fn); return w.seq; },
        cancelAnimationFrame: (id) => { w.frames.delete(id); },
        getComputedStyle: () => ({ position: w.position }),
        document: {
            createElement: () => { w.made++; return new Node(w, 1); },
            createTextNode: (v) => new Node(w, 3, v),
        },
        ...over,
    };
    vm.runInNewContext(source, env);
    w.el = (text) => {
        const el = w.body.appendChild(new Node(w, 1));
        if (text !== undefined) el.appendChild(new Node(w, 3, text));
        return el;
    };
    w.run = (ms) => {
        const until = w.t + ms;
        while (w.t < until) {
            w.t = Math.min(until, w.t + 10);
            for (const [id, x] of [...w.timers]) if (x.at <= w.t && w.timers.delete(id)) x.fn();
            for (const [id, fn] of [...w.frames]) if (w.frames.delete(id)) fn(w.t);
        }
    };
    w.alive = () => w.timers.size + w.frames.size + w.M.active();
    w.untilQuiet = () => {
        const from = w.t;
        while (w.alive() && w.t - from < 10000) w.run(10);
        return w.t - from;
    };
    w.std = { game: { peek: (id) => id === "common/core/Audio" ? { sendEvent: (...a) => w.sounds.push(a) } : null } };
    w.clean = (el, text) => {
        assert.equal(w.alive(), 0, "nothing runs");
        assert.deepEqual([...el.names], [], "no classes left");
        assert.equal(el.childNodes.filter((c) => c.nodeType === 1).length, 0, "no elements left");
        if (text !== undefined) assert.equal(el.textContent, text);
    };
    return w;
}

const { KINDS, LEAVES, SWAPS, SWEEPS, MAX_RUNS, MAX_SWEEPS, STEP, SOFT } = world().M.model;

function calls() {
    const out = [];
    for (const k of Object.keys(KINDS)) out.push({ name: "enter " + k, limit: KINDS[k].limit, go: (M, el) => M.enter(el, k), text: "10" });
    for (const k of Object.keys(LEAVES)) out.push({ name: "leave " + k, limit: { ms: 240, elements: 0, timers: 1 }, go: (M, el) => M.leave(el, k), text: "10", gone: true });
    for (const k of Object.keys(SWAPS)) out.push({ name: "swap " + k, limit: SWAPS[k].limit, go: (M, el) => M.swap(el, "20", { kind: k }), text: "20" });
    for (const k of Object.keys(SWEEPS)) out.push({ name: "sweep " + k, limit: { ms: 1000, elements: 2, timers: 1 }, go: (M, el) => M.sweep(el, { form: k }), text: "10" });
    out.push({ name: "count", limit: world().M.model.COUNT.limit, go: (M, el) => M.count(el, 20, { ms: 99999 }), text: "20" });
    return out;
}

for (const c of calls()) {
    test(c.name + " ends by itself inside its cost limit and cleans up", async () => {
        const w = world();
        const el = w.el("10");
        const done = c.go(w.M, el);
        let peak = 0;
        let ms = 0;
        while (w.alive() && ms < 10000) {
            peak = Math.max(peak, w.timers.size + w.frames.size);
            w.run(10);
            ms += 10;
        }
        assert.ok(ms <= c.limit.ms, `${ms} ms, limit ${c.limit.ms}`);
        assert.ok(w.made <= c.limit.elements, `${w.made} elements`);
        assert.ok(peak <= c.limit.timers, `${peak} timers`);
        assert.equal(await done, true);
        if (c.gone) {
            assert.deepEqual([...el.names], ["f1m-mo-gone"]);
            w.M.stop(el);
        }
        w.clean(el, c.text);
        assert.deepEqual(w.logs, []);
    });

    test(c.name + " leaves nothing running after stop, at any moment", async () => {
        for (const at of [0, 10, 50, 100, 200, 300]) {
            const w = world();
            const el = w.el("10");
            const done = c.go(w.M, el);
            w.run(at);
            w.M.stop(el);
            w.clean(el, c.text);
            await done;
            w.run(2000);
            w.clean(el, c.text);
        }
    });

    test(c.name + " survives its element being removed halfway", async () => {
        const w = world();
        const el = w.el("10");
        const done = c.go(w.M, el);
        w.run(60);
        w.body.removeChild(el);
        while (el.firstChild && el.childNodes.length > 1) el.removeChild(el.childNodes[1]);
        assert.ok(w.untilQuiet() < 1400);
        await done;
        w.M.stop(el);
        w.clean(el, c.text);
        assert.deepEqual(w.logs, []);
    });

    test(c.name + " stopped through its own handle leaves nothing running", async () => {
        const w = world();
        const el = w.el("10");
        const done = c.go(w.M, el);
        w.run(120);
        done.stop();
        assert.equal(w.alive(), 0);
        await done;
        w.run(2000);
        assert.equal(w.alive(), 0);
        assert.equal(el.textContent, c.text);
    });
}

test("stopping a parent stops what is inside it and nothing else", () => {
    const w = world();
    const row = w.el();
    const name = row.appendChild(new Node(w, 1));
    const other = w.el();
    w.M.enter(name, "join");
    w.M.enter(other, "rise");
    w.M.stop(row);
    assert.equal(w.M.active(), 1);
    w.M.stop();
    assert.equal(w.alive(), 0);
});

test("the function use returns ends everything and silences sound", () => {
    const w = world();
    const off = w.M.use(w.std);
    w.M.enter(w.el(), "finish");
    w.M.count(w.el("1"), 50);
    assert.equal(w.sounds.length, 1);
    off();
    assert.equal(w.alive(), 0);
    w.run(1000);
    w.M.enter(w.el(), "join");
    assert.equal(w.sounds.length, 1);
});

test("a burst stays under the global limits and still puts every value on screen", () => {
    const w = world();
    const els = [];
    for (let i = 0; i < 60; i++) {
        const el = w.el("old");
        els.push(el);
        w.M.swap(el, "new " + i);
        w.M.sweep(el);
    }
    assert.ok(w.M.active() <= MAX_RUNS);
    assert.ok(w.made <= MAX_SWEEPS * 2);
    w.untilQuiet();
    els.forEach((el, i) => w.clean(el, "new " + i));
});

test("a second swap before the first is through ends on the last value", () => {
    const w = world();
    const el = w.el("P3");
    w.M.swap(el, "P2");
    w.run(30);
    w.M.swap(el, "P1");
    w.untilQuiet();
    w.clean(el, "P1");
});

test("swap runs the caller's change once, also when the change throws", () => {
    const w = world();
    let n = 0;
    w.M.swap(w.el("a"), () => { n++; throw new Error("boom"); });
    w.untilQuiet();
    w.M.stop();
    assert.equal(n, 1);
    assert.equal(w.alive(), 0);
    w.M.swap(null, () => { n++; });
    assert.equal(n, 2);
});

test("the same kind again while it runs joins the running one", () => {
    const w = world();
    const el = w.el();
    const a = w.M.enter(el, "rise");
    w.run(50);
    w.M.enter(el, "rise");
    assert.equal(w.M.active(), 1);
    assert.ok(a.then);
    w.untilQuiet();
    w.clean(el);
});

test("entering while leaving shows the element", () => {
    const w = world();
    const el = w.el();
    w.M.leave(el, "left");
    w.run(50);
    w.M.enter(el, "join");
    w.untilQuiet();
    w.clean(el);
    w.M.leave(el, "join", { remove: true });
    w.untilQuiet();
    assert.equal(el.parentNode, null);
});

test("count goes one way, writes at most 30 times a second and ends on the exact value", () => {
    const w = world();
    const el = w.el("0");
    const seen = [];
    w.M.count(el, 1234.5, { ms: 600, decimals: 1, format: (n) => { seen.push(n); return n.toFixed(1); } });
    w.untilQuiet();
    assert.equal(el.textContent, "1234.5");
    assert.ok(seen.length <= 21, `${seen.length} writes`);
    seen.slice(1).forEach((n, i) => assert.ok(n >= seen[i]));
    w.M.count(el, null);
    w.M.count(el, "soon");
    assert.equal(el.textContent, "1234.5");
});

test("reduced motion moves nothing and still shows every value", () => {
    const w = world();
    assert.equal(w.M.reduced(true), true);
    for (const c of calls().filter((x) => !x.gone)) {
        const el = w.el("10");
        c.go(w.M, el);
        assert.equal(el.textContent, c.text);
        assert.ok([...el.names].every((n) => n === "f1m-mo-soft"));
        assert.ok(w.untilQuiet() <= SOFT + 50);
        w.clean(el, c.text);
    }
    assert.equal(w.made, 0);
    assert.equal(w.M.reduced(null), false);
});

test("sounds go through the game's audio module, once per burst, and can be left out", () => {
    const w = world();
    w.M.use(w.std);
    w.M.enter(w.el(), "order-refused");
    w.M.enter(w.el(), "order-refused");
    w.M.enter(w.el(), "join", { sound: false });
    w.M.enter(w.el(), "rise");
    assert.deepEqual(w.sounds, [["show_Toast", "toast", "red"]]);
    w.run(500);
    w.M.enter(w.el(), "order-refused");
    assert.equal(w.sounds.length, 2);
    w.M.use({ game: { peek: () => { throw new Error("gone"); } } });
    w.run(500);
    w.M.enter(w.el(), "order-refused");
    assert.equal(w.sounds.length, 2);
    w.M.use(w.std, { sound: false });
    w.M.enter(w.el(), "join");
    assert.equal(w.sounds.length, 2);
});

test("a sweep takes only plain colours and keeps an absolute element where it is", () => {
    const w = world();
    const el = w.el();
    w.M.sweep(el, { colour: "#e10600" });
    assert.ok(el.names.has("f1m-mo-host"));
    assert.equal(el.childNodes[0].childNodes[0].style.backgroundColor, "#e10600");
    w.M.stop();
    w.position = "absolute";
    w.M.sweep(el, { colour: "url(x)" });
    assert.ok(!el.names.has("f1m-mo-host"));
    assert.equal(el.childNodes[0].childNodes[0].style.backgroundColor, undefined);
});

test("kind names are forgiving and nonsense never throws", () => {
    const { M } = world();
    assert.equal(M.model.kindName("allReady"), "all-ready");
    assert.equal(M.model.kindName("ORDER_SENT"), "order-sent");
    assert.equal(M.model.kindName("refused"), "order-refused");
    assert.equal(M.model.kindName("constructor"), "rise");
    for (const f of ["enter", "leave", "swap", "count", "sweep", "stop"]) for (const x of [null, undefined, {}, 4]) M[f](x, x, x);
    assert.equal(M.active(), 0);
});

test("list items start one after another and the wait is capped", () => {
    const w = world();
    const el = w.el();
    w.M.enter(el, "rise", { order: 99 });
    assert.ok(el.names.has("f1m-mo-d11"));
    assert.ok(w.untilQuiet() <= 240 + 11 * STEP + 50);
    w.clean(el);
});

test("the stylesheet animates transform and opacity only, never loops, and matches the script's durations", () => {
    const frames = [...css.matchAll(/@keyframes ([\w-]+) \{((?: [\d%]+ \{[^}]*\})+) \}/g)];
    const names = new Set(frames.map((m) => m[1]));
    assert.equal(frames.length, css.split("@keyframes").length - 1);
    for (const [, name, body] of frames)
        for (const [, prop] of body.matchAll(/([\w-]+):/g)) assert.ok(prop === "transform" || prop === "opacity", `${name} animates ${prop}`);
    for (const bad of ["infinite", "iteration-count", "transition", "grid", "filter"]) assert.ok(!css.includes(bad), bad);
    assert.ok(!/var\([^)]*,/.test(css));
    const ms = (cls) => {
        const m = css.match(new RegExp(`\\.f1m-mo-${cls} \\{ animation-name: ([\\w-]+); animation-duration: (\\d+)ms`));
        assert.ok(m, "no rule for " + cls);
        assert.ok(names.has(m[1]), "no keyframes for " + cls);
        return Number(m[2]);
    };
    for (const k of [...Object.values(KINDS), ...Object.values(LEAVES)]) assert.equal(ms(k.cls), k.ms, k.cls);
    for (const s of Object.values(SWAPS)) {
        assert.equal(ms(s.out), s.outMs);
        assert.equal(ms(s.into), s.inMs);
    }
    for (const [f, t] of Object.entries(SWEEPS)) assert.equal(ms(`sweep-${f} \\.f1m-mo-bar`), t);
    assert.equal(ms("soft"), SOFT);
    for (let n = 1; n <= 11; n++) assert.ok(css.includes(`.f1m-mo-d${n} { animation-delay: ${n * STEP}ms; }`));
});
