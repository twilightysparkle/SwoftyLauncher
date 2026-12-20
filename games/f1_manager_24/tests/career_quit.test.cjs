"use strict";
const test = require("node:test");
const assert = require("node:assert");
const fs = require("node:fs");
const path = require("node:path");

const CAREER = path.join(__dirname, "..", "core", "std", "career.js");
const QUIET = path.join(__dirname, "..", "core", "lib", "quiet.js");

function loadQuiet(log) {
    let deps = null;
    let factory = null;
    new Function("define", fs.readFileSync(QUIET, "utf8"))((d, f) => { deps = d; factory = f; });
    const exports = {};
    factory.apply(null, deps.map((d) => (d === "exports" ? exports : d === "require" ? () => ({}) : log)));
    return exports;
}

function clock() {
    const timers = [];
    let now = 1000;
    return {
        now: () => now,
        setTimeout: (fn, ms) => { timers.push({ at: now + (ms || 0), fn, seq: timers.length }); return timers.length; },
        clearTimeout() {},
        async run(limit) {
            const end = now + limit;
            for (;;) {
                await Promise.resolve();
                await new Promise((r) => setImmediate(r));
                timers.sort((a, b) => a.at - b.at || a.seq - b.seq);
                if (!timers.length || timers[0].at > end)
                    break;
                const t = timers.shift();
                now = Math.max(now, t.at);
                t.fn();
            }
            now = end;
            await new Promise((r) => setImmediate(r));
        },
    };
}

function load(model) {
    const lines = [];
    const events = [];
    const log = {
        core: { info: (m) => lines.push(m), warn: (...a) => lines.push("WARN " + a.join(" ")), error: (...a) => lines.push("ERROR " + a.join(" ")), debug() {} },
        flush: () => { lines.push("<flush>"); return Promise.resolve(); },
    };
    const http = { stats: () => model.http() };
    const data = {
        get: (ctx, prop, fb) => (model.get(ctx, prop) ?? fb),
        getMany: (ctx, props) => Object.fromEntries(props.map((p) => [p, model.get(ctx, p)])),
        children: () => [],
    };
    let factory = null;
    let deps = null;
    new Function("define", fs.readFileSync(CAREER, "utf8"))((d, f) => { deps = d; factory = f; });
    const exports = {};
    const quiet = loadQuiet(log);
    const lookup = { "../lib/log": log, "../lib/quiet": quiet, "../lib/http": http, "../lib/game": {}, "../lib/data": data };
    factory.apply(null, deps.map((d) => (d === "exports" ? exports : d === "require" ? () => ({}) : lookup[d])));
    const M = { Engine: { sendEvent: (name) => events.push(name) } };
    return { career: exports, M, lines, events, quiet };
}

async function withClock(fn) {
    const c = clock();
    const saved = { setTimeout: globalThis.setTimeout, clearTimeout: globalThis.clearTimeout, now: Date.now };
    globalThis.setTimeout = c.setTimeout;
    globalThis.clearTimeout = c.clearTimeout;
    Date.now = c.now;
    try {
        await fn(c);
    }
    finally {
        globalThis.setTimeout = saved.setTimeout;
        globalThis.clearTimeout = saved.clearTimeout;
        Date.now = saved.now;
    }
}

test("QuitGame waits for a quiet save, an idle loopback and a quiet hub, then goes out from a fresh timer", async () => {
    await withClock(async (c) => {
        const state = { mod: [1], size: "1 MB", busy: true, queue: 2 };
        const model = {
            get: (ctx, prop) => (prop === "modificationTime" ? state.mod : prop === "dataSize" ? state.size : prop === "isBusy" ? state.busy : prop === "savingState" ? 0 : prop === "playerTeamID" ? 3 : undefined),
            http: () => ({ waiting: state.queue, active: 0 }),
        };
        const { career, M, lines, events } = load(model);
        const done = career.settleThenQuit(M, "save3");
        await c.run(1500);
        state.mod = [2];
        await c.run(2000);
        assert.deepStrictEqual(events, []);
        state.busy = false;
        await c.run(2500);
        assert.deepStrictEqual(events, [], "still draining the loopback");
        state.queue = 0;
        await c.run(2500);
        assert.deepStrictEqual(events, [], "the event waits for its own delay");
        await c.run(1000);
        assert.deepStrictEqual(events, ["QuitGame"]);
        await done;
        const text = lines.join("\n");
        assert.match(text, /save settled after/);
        assert.match(text, /loopback idle after/);
        assert.match(text, /hub quiet after/);
        assert.ok(text.indexOf("sending QuitGame") < text.indexOf("<flush>"), "the last line is flushed before the event");
    });
});

test("a save that never settles is capped at 30 s, logged, and QuitGame still goes out", async () => {
    await withClock(async (c) => {
        let n = 0;
        const model = {
            get: (ctx, prop) => (prop === "modificationTime" ? [++n] : prop === "isBusy" ? false : undefined),
            http: () => ({ waiting: 0, active: 0 }),
        };
        const { career, M, lines, events } = load(model);
        const done = career.settleThenQuit(M, "save3");
        await c.run(120000);
        await done;
        assert.deepStrictEqual(events, ["QuitGame"]);
        assert.match(lines.join("\n"), /did not settle in 30\d{3} ms, quitting anyway/);
    });
});

test("QuitGame is never sent inside the call that starts the settle", async () => {
    await withClock(async (c) => {
        const model = { get: () => undefined, http: () => ({ waiting: 0, active: 0 }) };
        const { career, M, events } = load(model);
        career.settleThenQuit(M, "save1");
        assert.deepStrictEqual(events, []);
        await c.run(20000);
        assert.deepStrictEqual(events, ["QuitGame"]);
    });
});

function pollerOn(quiet, reads, name) {
    return () => { if (!quiet.gate(name)) reads.push(Date.now()); };
}

test("no poll fires in the quit window, and polling resumes once the main menu is back", async () => {
    await withClock(async (c) => {
        const model = { get: () => undefined, http: () => ({ waiting: 0, active: 0 }) };
        const { career, M, lines, events, quiet } = load(model);
        const listeners = [];
        M.Nav = { onChange: { add: (f) => listeners.push(f), remove: (f) => { const i = listeners.indexOf(f); if (i >= 0) listeners.splice(i, 1); } } };
        M.Screens = { ScreenID: { MainMenu: 7 } };
        const reads = [];
        const poll = pollerOn(quiet, reads, "the core poll");
        poll();
        assert.strictEqual(reads.length, 1, "polls before the window");
        career.settleThenQuit(M, "save2");
        poll();
        await c.run(20000);
        poll();
        assert.deepStrictEqual(events, ["QuitGame"]);
        assert.strictEqual(reads.length, 1, "no read from the settle wait through QuitGame");
        assert.ok(quiet.held());
        listeners.slice().forEach((f) => f({ screenID: 3 }));
        poll();
        assert.strictEqual(reads.length, 1, "another screen is not the main menu");
        listeners.slice().forEach((f) => f({ screenID: 7 }));
        assert.ok(!quiet.held());
        poll();
        assert.strictEqual(reads.length, 2, "reads again after the menu is back");
        const text = lines.join("\n");
        assert.match(text, /quit window: open \(career quit\)/);
        assert.match(text, /quit window: paused the core poll/);
        assert.match(text, /quit window: closed \(career quit\)/);
        assert.match(text, /quit window: resumed the core poll/);
        assert.ok(text.indexOf("paused the core poll") < text.indexOf("closed (career quit)"));
        assert.strictEqual(listeners.length, 0, "the menu watcher removes itself");
    });
});

test("a window nobody closes ends by itself and says so", async () => {
    await withClock(async (c) => {
        const model = { get: () => undefined, http: () => ({ waiting: 0, active: 0 }) };
        const { career, M, lines, quiet } = load(model);
        const reads = [];
        const poll = pollerOn(quiet, reads, "the slot watch");
        career.settleThenQuit(M, "save2");
        await c.run(20000);
        poll();
        assert.strictEqual(reads.length, 0);
        await c.run(100000);
        poll();
        assert.strictEqual(reads.length, 1);
        assert.match(lines.join("\n"), /was never released, ending it after 90000 ms/);
    });
});

test("a window opened with its own length ends after that length and says so", async () => {
    await withClock(async (c) => {
        const model = { get: () => undefined, http: () => ({ waiting: 0, active: 0 }) };
        const { lines, quiet } = load(model);
        const reads = [];
        const poll = pollerOn(quiet, reads, "the slot watch");
        quiet.hold("career load", 15000);
        poll();
        assert.strictEqual(reads.length, 0);
        await c.run(14000);
        poll();
        assert.strictEqual(reads.length, 0);
        await c.run(2000);
        poll();
        assert.strictEqual(reads.length, 1);
        assert.match(lines.join("\n"), /career load was never released, ending it after 15000 ms/);
    });
});

test("the start waits for a busy save to clear and a slot that changes, then logs how long it took", async () => {
    await withClock(async (c) => {
        const state = { mod: [1], busy: true };
        const model = {
            get: (ctx, prop) => (prop === "modificationTime" ? state.mod : prop === "dataSize" ? "1 MB" : prop === "isBusy" ? state.busy : prop === "savingState" ? 0 : undefined),
            http: () => ({ waiting: 0, active: 0 }),
        };
        const { career, lines } = load(model);
        let finished = false;
        const done = career.settleBeforeStart("save3").then(() => { finished = true; });
        await c.run(3000);
        assert.strictEqual(finished, false, "isBusy holds it");
        state.busy = false;
        state.mod = [2];
        await c.run(600);
        assert.strictEqual(finished, false, "a changed slot restarts the quiet time");
        await c.run(1500);
        await done;
        assert.match(lines.join("\n"), /career start: save settled after \d+ ms \(save3/);
    });
});

test("the start wait is capped at 15 s and logs that it was capped", async () => {
    await withClock(async (c) => {
        let n = 0;
        const model = { get: (ctx, prop) => (prop === "modificationTime" ? [++n] : prop === "isBusy" ? false : undefined), http: () => ({ waiting: 0, active: 0 }) };
        const { career, lines } = load(model);
        const done = career.settleBeforeStart("save3");
        await c.run(40000);
        await done;
        assert.match(lines.join("\n"), /settle capped after 15\d{3} ms/);
    });
});

test("no slot means no wait", async () => {
    const { career } = load({ get: () => undefined, http: () => ({ waiting: 0, active: 0 }) });
    await career.settleBeforeStart(null);
});

function dayModel(state) {
    return {
        get: (ctx, prop) => (ctx && ctx[0] === "MainHud" && prop === "advancing" ? state.adv : prop === "isBusy" ? false : prop === "playerTeamID" ? 5 : undefined),
        http: () => ({ waiting: 0, active: 0 }),
    };
}

async function runUntil(c, cond, limit) {
    for (let t = 0; t < limit && !cond(); t += 100)
        await c.run(100);
}

test("QuitGame is not sent while days advance: Stop goes out once and QuitGame follows a second after the day ends", async () => {
    await withClock(async (c) => {
        const state = { adv: true };
        const { career, M, lines, events } = load(dayModel(state));
        const done = career.settleThenQuit(M, "save9");
        await c.run(8000);
        assert.deepStrictEqual(events, ["AdvanceToNextEvent"], "Stop, and no QuitGame while the day runs");
        await c.run(20000);
        assert.deepStrictEqual(events, ["AdvanceToNextEvent"], "Stop is pressed once");
        state.adv = false;
        await c.run(900);
        assert.deepStrictEqual(events, ["AdvanceToNextEvent"], "the day must stay ended for a second");
        await c.run(1000);
        assert.deepStrictEqual(events, ["AdvanceToNextEvent", "QuitGame"]);
        await done;
        const text = lines.join("\n");
        assert.match(text, /days are advancing, pressing Stop and waiting for the day in progress to end/);
        assert.match(text, /the day ended after \d+ ms/);
        assert.ok(text.indexOf("the day ended") < text.indexOf("sending QuitGame"));
    });
});

test("days that never stop are capped at 60 s, logged, and QuitGame still goes out", async () => {
    await withClock(async (c) => {
        const state = { adv: true };
        const { career, M, lines, events } = load(dayModel(state));
        const done = career.settleThenQuit(M, "save9");
        await c.run(64000);
        assert.deepStrictEqual(events, ["AdvanceToNextEvent"]);
        await c.run(10000);
        await done;
        assert.deepStrictEqual(events, ["AdvanceToNextEvent", "QuitGame"]);
        assert.match(lines.join("\n"), /days still advance after 60\d{3} ms, quitting anyway/);
    });
});

test("the native state's advancing counts when the hub model says nothing", async () => {
    await withClock(async (c) => {
        const state = { adv: undefined };
        const nat = { adv: true, calls: 0 };
        const { career, M, events } = load(dayModel(state));
        career.setNative({ ready: Promise.resolve(true), call: (cap, method) => { nat.calls++; return Promise.resolve(cap === "game" && method === "state" ? { status: "ok", result: { advancing: nat.adv } } : { status: "refused" }); } });
        const done = career.settleThenQuit(M, "save9");
        await c.run(15000);
        assert.deepStrictEqual(events, ["AdvanceToNextEvent"]);
        assert.ok(nat.calls > 0);
        nat.adv = false;
        await c.run(3000);
        await done;
        assert.deepStrictEqual(events, ["AdvanceToNextEvent", "QuitGame"]);
    });
});

test("days that start in the last moment before QuitGame are waited for too", async () => {
    await withClock(async (c) => {
        const state = { adv: false };
        const { career, M, lines, events } = load(dayModel(state));
        const done = career.settleThenQuit(M, "save9");
        await runUntil(c, () => lines.some((l) => /sending QuitGame/.test(l)), 30000);
        state.adv = true;
        await c.run(5000);
        assert.deepStrictEqual(events, ["AdvanceToNextEvent"]);
        assert.match(lines.join("\n"), /days started advancing again before QuitGame went out/);
        state.adv = false;
        await c.run(3000);
        await done;
        assert.deepStrictEqual(events, ["AdvanceToNextEvent", "QuitGame"]);
    });
});

test("a native side that never answers does not hold QuitGame up", async () => {
    await withClock(async (c) => {
        const { career, M, events } = load(dayModel({ adv: false }));
        career.setNative({ ready: Promise.resolve(true), call: () => new Promise(() => {}) });
        const done = career.settleThenQuit(M, "save9");
        await c.run(12000);
        await done;
        assert.deepStrictEqual(events, ["QuitGame"]);
    });
});
