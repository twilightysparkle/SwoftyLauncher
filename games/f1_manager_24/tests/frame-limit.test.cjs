"use strict";
const test = require("node:test");
const assert = require("node:assert");
const fs = require("node:fs");
const path = require("node:path");

const CORE = path.join(__dirname, "..", "core");

function load(answer) {
    const calls = [];
    const sent = [];
    const screen = { now: null };
    const modules = {
        "project/utils/RaceWeekendNavigation": { get: () => screen.now },
        "project/data/RaceWeekendScreens": { ScreenID: { Home: 1, PreSession: 2, PreSessionDriverSetup: 3, PreSessionCarStrategy: 4 } },
    };
    const log = { core: { info() {}, warn() {}, error() {} }, scoped: () => log.core };
    let filter = null;
    const trigger = { filter: (fn) => { filter = fn; return { remove() {} }; }, hooked: () => true, send: (args) => sent.push(args) };
    const lookup = {
        "../lib/log": log,
        "../lib/trigger": trigger,
        "../lib/data": { get: (at, name, other) => other, available: () => false },
        "../lib/game": { peek: (id) => (screen.now === null ? null : modules[id] || null) },
        "./native": { callFor: (addon, capability, method, args) => { calls.push({ addon, capability, method, on: args.on }); return Promise.resolve((typeof answer === "function" ? answer() : answer) || { status: "ok" }); } },
    };
    let deps = null;
    let factory = null;
    new Function("define", fs.readFileSync(path.join(CORE, "std/gate.js"), "utf8"))((d, f) => { deps = d; factory = f; });
    const exports = {};
    factory.apply(null, deps.map((d) => (d === "exports" ? exports : d === "require" ? () => ({}) : lookup[d])));
    return {
        gate: exports.forAddon("swofty.mp", ["race.control"]), drop: exports.drop, calls, sent, screen,
        press: () => filter(["PreSessionClosed"]),
    };
}

const flush = async () => { for (let i = 0; i < 4; i++) await Promise.resolve(); };

test("a kept start asks for the frame limit and goes on asking until it is sent", async (t) => {
    t.mock.timers.enable({ apis: ["setTimeout", "Date"], now: 1000 });
    const w = load();
    await w.gate.hold("the room");
    assert.deepStrictEqual(w.calls, []);
    assert.ok(w.press());
    assert.deepStrictEqual(w.calls, [{ addon: "swofty.mp", capability: "race.control", method: "frame_limit", on: true }]);
    await flush();
    for (let i = 0; i < 5; i++) t.mock.timers.tick(1000);
    await flush();
    for (let i = 0; i < 5; i++) t.mock.timers.tick(1000);
    assert.deepStrictEqual(w.calls.map((c) => c.on), [true, true, true]);
    await w.gate.start();
    assert.strictEqual(w.sent.length, 1);
    assert.deepStrictEqual(w.calls.map((c) => c.on), [true, true, true, false]);
    t.mock.timers.tick(20000);
    assert.strictEqual(w.calls.length, 4);
});

test("a dropped start and a released hold let the limit go once", async (t) => {
    t.mock.timers.enable({ apis: ["setTimeout", "Date"], now: 1000 });
    const w = load();
    await w.gate.hold("the room");
    w.press();
    w.drop("the host's session");
    assert.deepStrictEqual(w.calls.map((c) => c.on), [true, false]);
    w.press();
    await w.gate.release();
    await w.gate.release();
    assert.deepStrictEqual(w.calls.map((c) => c.on), [true, false, true, false]);
    t.mock.timers.tick(20000);
    assert.strictEqual(w.calls.length, 4);
});

test("a native core that refuses it is asked once a wait", async (t) => {
    t.mock.timers.enable({ apis: ["setTimeout", "Date"], now: 1000 });
    const w = load({ status: "refused", reason: "unknown method race.control.frame_limit" });
    await w.gate.hold("the room");
    w.press();
    await flush();
    t.mock.timers.tick(20000);
    assert.strictEqual(w.calls.length, 1);
    await w.gate.start();
    assert.strictEqual(w.calls.length, 1);
});

test("one that can't take it now is asked again", async (t) => {
    t.mock.timers.enable({ apis: ["setTimeout", "Date"], now: 1000 });
    const w = load({ status: "unavailable", reason: "no launcher is connected" });
    await w.gate.hold("the room");
    w.press();
    await flush();
    for (let i = 0; i < 5; i++) t.mock.timers.tick(1000);
    assert.strictEqual(w.calls.length, 2);
});

test("a start kept for a room whose launcher is gone for a minute is let go and said once", async (t) => {
    t.mock.timers.enable({ apis: ["setTimeout", "Date"], now: 1000 });
    const seconds = async (n) => { for (let i = 0; i < n; i++) { t.mock.timers.tick(1000); await flush(); } };
    const gone = { status: "unavailable", reason: "no launcher is connected" };
    let answer = gone;
    let alone = 0;
    const w = load(() => answer);
    w.gate.onAlone(() => { alone += 1; });
    await w.gate.hold("the room");
    w.press();
    await flush();
    await seconds(40);
    answer = null;
    await seconds(10);
    answer = gone;
    await seconds(55);
    assert.ok(w.gate.kept && w.gate.held && alone === 0, "a launcher that came back starts the minute again");
    await seconds(15);
    assert.strictEqual(alone, 1);
    assert.strictEqual(w.sent.length, 0);
    assert.ok(!w.gate.kept && !w.gate.held);
    assert.ok(!w.press(), "the next press is the game's own");
});

test("a start stays kept while the frame limit is unavailable for another reason", async (t) => {
    t.mock.timers.enable({ apis: ["setTimeout", "Date"], now: 1000 });
    const w = load({ status: "unavailable", reason: "ue.gengine" });
    await w.gate.hold("the room");
    w.press();
    for (let i = 0; i < 200; i++) { t.mock.timers.tick(1000); await flush(); }
    assert.ok(w.gate.kept && w.sent.length === 0);
});

test("leaving the pre-session screen lets the limit go, and coming back asks again", async (t) => {
    t.mock.timers.enable({ apis: ["setTimeout", "Date"], now: 1000 });
    const w = load();
    w.screen.now = 2;
    await w.gate.hold("the room");
    w.press();
    assert.deepStrictEqual(w.calls.map((c) => c.on), [true]);
    w.screen.now = 1;
    for (let i = 0; i < 20; i++)
        t.mock.timers.tick(1000);
    assert.deepStrictEqual(w.calls.map((c) => c.on), [true, false]);
    assert.ok(w.gate.kept);
    w.screen.now = 3;
    t.mock.timers.tick(1000);
    assert.deepStrictEqual(w.calls.map((c) => c.on), [true, false, true]);
    await w.gate.start();
    assert.deepStrictEqual(w.calls.map((c) => c.on), [true, false, true, false]);
});
