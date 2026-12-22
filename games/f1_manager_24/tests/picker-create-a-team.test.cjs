"use strict";
const test = require("node:test");
const assert = require("node:assert");
const fs = require("node:fs");
const path = require("node:path");

const LIB = path.join(__dirname, "..", "core", "lib");

function load(file, lookup) {
    let deps = null;
    let factory = null;
    new Function("define", fs.readFileSync(file, "utf8"))((d, f) => { deps = d; factory = f; });
    const exports = {};
    factory.apply(null, deps.map((d) => (d === "exports" ? exports : d === "require" ? () => ({}) : lookup[d])));
    return exports;
}

function anything() {
    const target = function () {};
    return new Proxy(target, {
        get: (t, k) => (k === "then" ? undefined : k === "prototype" ? t.prototype : k === Symbol.toPrimitive ? () => "" : anything()),
        apply: () => anything(),
        construct: () => ({}),
    });
}

const ScreenID = { None: 0, MainMenu: 1, NewGame: 2, FrontendCinematics: 3, CreateASeason: 4, Load: 5, NewGameSettings: 6 };

async function boot(types) {
    const log = { core: { info() {}, warn() {}, error() {}, debug() {} }, flush: () => Promise.resolve() };
    const sent = [];
    const visited = [];
    let here = ScreenID.MainMenu;
    const listeners = [];
    const Nav = {
        set(id) { visited.push(id); here = id; listeners.forEach((f) => f({ screenID: id })); },
        get: () => here,
        popPrevScreen() {},
        onChange: { add: (f) => listeners.push(f) },
    };
    const Engine = { sendEvent: (n, a) => sent.push(a === undefined ? n : n + ":" + a) };
    const mods = new Proxy({}, { get: (_, k) => (k === "then" ? undefined : anything()) });
    const loaded = new Proxy({}, {
        get: (_, k) => k === "then" ? undefined : ({
            "project/utils/FrontendNavigation": Nav,
            "project/data/FrontendScreens": { ScreenID },
            "common/core/Engine": Engine,
            "project/data/FrontendData": { screens: [], screensLUT: {} },
            "common/lib/preact": { h: () => ({}), Component: class {} },
        })[k] || mods[k],
    });
    const game = { loadAll: () => Promise.resolve(loaded), load: () => new Promise(() => {}) };
    const http = { stats: () => ({ waiting: 0, active: 0 }), request: () => Promise.resolve({ status: 200, json: null }), failure: (r) => new Error("HTTP " + r.status) };
    const quiet = load(path.join(LIB, "quiet.js"), { "./log": log });
    const career = load(path.join(LIB, "..", "std", "career.js"), { "../lib/log": log, "../lib/quiet": quiet, "../lib/http": http, "../lib/game": game, "../lib/data": { get: () => undefined, getMany: () => ({}), children: () => [] } });
    career.setup({ bridge: { career: "http://127.0.0.1:1/career" }, careers: types, records: {} }, { emit() {} });
    const picker = load(path.join(LIB, "picker.js"), { "./log": log, "./quiet": quiet, "./game": game, "./style": { link() {} }, "../std/strings": {}, "../std/career": career });
    global.window = global.window || { addEventListener() {} };
    await picker.install({ uiRoot: "", base: "" });
    return { Nav, Engine, picker, visited, sent, career };
}

const SEASONS = [
    { id: "a/2021", addon: "a", key: "a/2021", name: "2021", year: 2021, custom_team: true },
    { id: "b/legacy", addon: "b", key: "b/legacy", name: "Legacy", year: 2000 },
];

test("Create a Team from the main menu opens the season picker, and the picker goes on to Create a Season", async () => {
    const t = await boot(SEASONS);
    t.Nav.set(ScreenID.CreateASeason);
    assert.deepStrictEqual(t.visited, [t.picker.PICKER_ID]);
    t.Nav.set(ScreenID.CreateASeason);
    assert.deepStrictEqual(t.visited, [t.picker.PICKER_ID, ScreenID.CreateASeason]);
});

test("only the stock career and the careers that opt in are offered for Create a Team", async () => {
    const t = await boot(SEASONS);
    assert.deepStrictEqual(t.career.list().filter((c) => c.stock || c.custom_team === true).map((c) => c.id), ["stock", "a/2021"]);
});

test("with no career that offers Create a Team the stock flow is untouched", async () => {
    const t = await boot([SEASONS[1]]);
    t.Nav.set(ScreenID.CreateASeason);
    assert.deepStrictEqual(t.visited, [ScreenID.CreateASeason]);
});

test("a closed career type is not offered for a new career, and its saved careers are still known", async () => {
    const t = await boot([Object.assign({ closed: true }, SEASONS[0]), SEASONS[1]]);
    t.Nav.set(ScreenID.CreateASeason);
    assert.deepStrictEqual(t.visited, [ScreenID.CreateASeason]);
    assert.deepStrictEqual(t.picker.listed(false).map((c) => c.id), ["stock", "b/legacy"]);
    assert.strictEqual(t.career.find("a/2021").name, "2021");
});

test("with every career type closed New Career goes straight to the stock flow", async () => {
    for (const [closed, screen] of [[true, ScreenID.FrontendCinematics], [false, undefined]]) {
        const t = await boot(SEASONS.map((c) => Object.assign({}, c, { closed })));
        t.Nav.set(ScreenID.FrontendCinematics);
        assert.deepStrictEqual(t.visited, [screen || t.picker.PICKER_ID]);
    }
});

test("the picker strip scrolls the focused item into view and follows the wheel", async () => {
    const t = await boot(SEASONS);
    const strip = { scrollLeft: 0, clientWidth: 1000 };
    t.picker.reveal(strip, { offsetLeft: 3000, offsetWidth: 300 });
    assert.strictEqual(strip.scrollLeft, 3000 + 300 - 1000 + 16);
    t.picker.reveal(strip, { offsetLeft: 0, offsetWidth: 300 });
    assert.strictEqual(strip.scrollLeft, 0);
    t.picker.reveal(strip, { offsetLeft: 100, offsetWidth: 300 });
    assert.strictEqual(strip.scrollLeft, 0);
    t.picker.wheel(strip, { deltaX: 0, deltaY: 120 });
    assert.strictEqual(strip.scrollLeft, 120);
    t.picker.wheel(strip, { deltaX: -50, deltaY: 10 });
    assert.strictEqual(strip.scrollLeft, 70);
});

test.after(() => setImmediate(() => process.exit(process.exitCode || 0)));
