"use strict";
const test = require("node:test");
const assert = require("node:assert");
const fs = require("node:fs");
const path = require("node:path");

const LIB = path.join(__dirname, "..", "core", "lib");
const TYPE = { id: "swofty.f1m-seasons-2014/2014", addon: "swofty.f1m-seasons-2014", key: "2014", name: "2014 Season", year: 2014 };
const ScreenID = { None: 0, MainMenu: 1, NewGame: 2, FrontendCinematics: 3, CreateASeason: 4, Load: 5, NewGameSettings: 6 };
const ENGINE = "common/core/Engine";

function load(file, lookup) {
    let deps = null;
    let factory = null;
    new Function("define", fs.readFileSync(file, "utf8"))((d, f) => { deps = d; factory = f; });
    const exports = {};
    factory.apply(null, deps.map((d) => (d === "exports" ? exports : d === "require" ? () => ({}) : lookup[d])));
    return exports;
}

function anything() {
    return new Proxy(function () {}, {
        get: (t, k) => (k === "then" ? undefined : k === "prototype" ? t.prototype : k === Symbol.toPrimitive ? () => "" : anything()),
        apply: () => anything(),
        construct: () => ({}),
    });
}

const settle = async () => { for (let i = 0; i < 40; i++) await new Promise((r) => setImmediate(r)); };

function later() {
    const out = {};
    out.promise = new Promise((resolve) => { out.resolve = resolve; });
    return out;
}

function page(disk, over) {
    const o = over || {};
    const sent = [];
    const overlays = [];
    const lines = [];
    const say = (...a) => lines.push(a.join(" "));
    const log = { core: { info: say, warn: say, error: say, debug() {} }, flush: () => Promise.resolve() };
    const Engine = { sendEvent: (n, a) => sent.push(a === undefined ? n : n + ":" + a) };
    const Nav = { set() {}, get: () => ScreenID.MainMenu, popPrevScreen() {}, onChange: { add() {}, remove() {} } };
    const mods = {
        "project/utils/FrontendNavigation": Nav,
        "project/data/FrontendScreens": { ScreenID },
        [ENGINE]: Engine,
        "project/data/FrontendData": { screens: [], screensLUT: {} },
        "common/lib/preact": {
            h: (type, props) => ({ type, props }),
            Component: class { setState(s) { this.state = Object.assign({}, this.state, s); if ("o" in s) overlays.push(s.o); } },
            render: (tree) => { if (typeof tree.type === "function") new tree.type(tree.props || {}); },
        },
    };
    const loaded = new Proxy({}, { get: (_, k) => (k === "then" ? undefined : mods[k] || anything()) });
    const game = {
        loadAll: (ids) => (ids.length > 5 && o.modules ? o.modules.promise.then(() => loaded) : Promise.resolve(loaded)),
        load: (id) => (id === ENGINE ? Promise.resolve(Engine) : new Promise(() => {})),
    };
    const http = {
        stats: () => ({ waiting: 0, active: 0 }),
        failure: (r) => new Error("HTTP " + r.status),
        request: async (method, url, body) => {
            if (disk.busy && disk.busy())
                return Promise.reject(new Error("timed out"));
            const route = url.replace("http://bridge", "").split("?")[0];
            if (route === "/pending" && method === "GET") {
                const p = disk.pending;
                if (o.answer)
                    await o.answer.promise;
                return { status: 200, json: p };
            }
            if (route === "/pending") {
                const doc = JSON.parse(body);
                disk.stages.push(doc.stage);
                disk.pending = doc.career === null ? null : doc;
                return { status: 200, json: doc };
            }
            if (route === "/start") {
                disk.starts++;
                if (o.start)
                    await o.start.promise;
                disk.year = TYPE.year;
                return { status: 200, json: { ok: true, slot: JSON.parse(body).slot } };
            }
            if (route === "/of")
                return { status: 200, json: disk.year === TYPE.year ? { career: TYPE.id, year: TYPE.year } : { career: "stock", year: 2024 } };
            return { status: 404, json: null };
        },
    };
    const element = () => ({ appendChild(c) { c.parentNode = this; }, style: {} });
    global.document = { createElement: element, body: element() };
    global.window = { addEventListener() {} };
    const quiet = load(path.join(LIB, "quiet.js"), { "./log": log });
    const data = { get: (p, prop, d) => d, getMany: () => ({}), children: () => [], raw: () => null };
    const career = load(path.join(LIB, "..", "std", "career.js"), { "../lib/log": log, "../lib/quiet": quiet, "../lib/http": http, "../lib/game": game, "../lib/data": data });
    career.setup({ bridge: { career: "http://bridge" }, careers: o.types || [TYPE], records: {} }, { emit() {} });
    const strings = { text: (v) => String(v) };
    const picker = load(path.join(LIB, "picker.js"), { "./log": log, "./quiet": quiet, "./game": game, "./style": { link() {} }, "../std/strings": strings, "../std/career": career });
    return { career, picker, Engine, sent, overlays, lines, install: () => picker.install({ uiRoot: "", base: "" }) };
}

function waitingFor(stage, more) {
    return { stages: [], starts: 0, year: 2024, pending: Object.assign({ career: TYPE.id, team: 3, slot: "save92", stage, why: null, since: 1798007277 }, more) };
}

const opened = (sent) => sent.filter((s) => /^(LoadGame|ContinueGame|NewCareer|StartScenario)/.test(s));

test("Continue pressed while the launcher still writes the season is not passed on, and the overlay is up", async () => {
    const disk = waitingFor("born-quit");
    const start = later();
    const p = page(disk, { start });
    await p.picker.guard();
    await p.install();
    await settle();
    assert.deepStrictEqual(disk.stages, ["born-start"]);
    assert.strictEqual(disk.starts, 1);
    const up = p.overlays[p.overlays.length - 1];
    assert.strictEqual(up.year, 2014);
    assert.strictEqual(up.step, "Building the 2014 season");
    p.Engine.sendEvent("ContinueGame");
    p.Engine.sendEvent("LoadGame", "save92");
    p.Engine.sendEvent("NewCareer");
    p.Engine.sendEvent("StartScenario", 1, 3);
    await settle();
    assert.deepStrictEqual(opened(p.sent), []);
    assert.ok(p.lines.some((l) => /ContinueGame came while the season is being put in/.test(l)));
    await assert.rejects(p.career.load("save92"), /season is still being put/, "an addon's load is held too");
    start.resolve();
    await settle();
    assert.deepStrictEqual(opened(p.sent), ["LoadGame:save92"], "only the start's own load");
    assert.strictEqual(disk.pending.stage, "born-loaded");
    p.Engine.sendEvent("ContinueGame");
    await settle();
    assert.deepStrictEqual(opened(p.sent), ["LoadGame:save92"], "nothing follows it while the game opens the season");
});

test("Continue pressed before the picker is installed waits for the launcher's answer and is dropped", async () => {
    const disk = waitingFor("born-quit");
    const answer = later();
    const modules = later();
    const p = page(disk, { answer, modules });
    await p.picker.guard();
    const installing = p.install();
    p.Engine.sendEvent("ContinueGame");
    await settle();
    assert.deepStrictEqual(opened(p.sent), []);
    answer.resolve();
    await settle();
    assert.strictEqual(p.career.isFlowing(), true, "the gap before runStart counts as the start");
    p.Engine.sendEvent("ContinueGame");
    await settle();
    assert.deepStrictEqual(opened(p.sent), []);
    modules.resolve();
    await installing;
    await settle();
    assert.deepStrictEqual(opened(p.sent), ["LoadGame:save92"]);
});

test("Continue pressed before the answer goes on by itself when no season start waits", async () => {
    const disk = { stages: [], starts: 0, year: 2024, pending: null };
    const answer = later();
    const p = page(disk, { answer });
    await p.picker.guard();
    p.Engine.sendEvent("ContinueGame");
    await settle();
    assert.deepStrictEqual(opened(p.sent), []);
    answer.resolve();
    await settle();
    assert.deepStrictEqual(opened(p.sent), ["ContinueGame"]);
    await p.install();
    p.Engine.sendEvent("LoadGame", "save3");
    await settle();
    assert.deepStrictEqual(opened(p.sent), ["ContinueGame", "LoadGame:save3"]);
});

test("a menu the picker can't be installed on is not held for good", async (c) => {
    const disk = waitingFor("born-quit");
    const p = page(disk);
    await p.picker.guard();
    await settle();
    p.Engine.sendEvent("ContinueGame");
    await settle();
    assert.deepStrictEqual(opened(p.sent), []);
    p.career.stopWaiting();
    p.Engine.sendEvent("ContinueGame");
    await settle();
    assert.deepStrictEqual(opened(p.sent), ["ContinueGame"]);
});

test("without season careers the game's menu is left alone", async () => {
    const p = page({ stages: [], starts: 0, year: 2024, pending: null }, { types: [] });
    const send = p.Engine.sendEvent;
    assert.strictEqual(await p.picker.guard(), false);
    assert.strictEqual(p.Engine.sendEvent, send);
});

test("the order of 23 December: the career opened during /start, the hub goes back once and the season opens", { timeout: 5000 }, async (c) => {
    const disk = waitingFor("born-start");
    disk.year = TYPE.year;
    c.mock.timers.enable({ apis: ["setTimeout", "Date"], now: 1798007296000 });
    const hub = page(disk);
    const reached = hub.career.resumeCreated();
    for (let i = 0; i < 100; i++) {
        c.mock.timers.tick(250);
        await new Promise((r) => setImmediate(r));
    }
    await reached;
    assert.deepStrictEqual(hub.sent, ["QuitGame"], "no save, one way back");
    assert.strictEqual((await hub.career.created()).seasoned, false);
    c.mock.timers.reset();

    const menu = page(disk);
    await menu.picker.guard();
    await menu.install();
    await settle();
    assert.deepStrictEqual(opened(menu.sent), ["LoadGame:save92"]);
    assert.strictEqual(disk.pending.stage, "born-loaded");

    const second = page(disk);
    await second.career.resumeCreated();
    assert.deepStrictEqual(await second.career.created(), { slot: "save92", career: TYPE.id, seasoned: true });
    assert.deepStrictEqual(second.sent, []);
    assert.strictEqual(disk.pending, null);
});

test("a hub that opens while the launcher answers nothing but /start asks again and still goes back for the season", { timeout: 5000 }, async (c) => {
    const disk = waitingFor("born-start");
    c.mock.timers.enable({ apis: ["setTimeout", "Date"], now: 1798007296000 });
    const free = Date.now() + 12000;
    disk.busy = () => {
        if (Date.now() < free)
            return true;
        disk.year = TYPE.year;
        return false;
    };
    const hub = page(disk);
    const reached = hub.career.resumeCreated();
    for (let i = 0; i < 160; i++) {
        c.mock.timers.tick(250);
        await new Promise((r) => setImmediate(r));
    }
    await reached;
    assert.deepStrictEqual(await hub.career.created(), { slot: "save92", career: TYPE.id, seasoned: false });
    assert.deepStrictEqual(hub.sent, ["QuitGame"]);
});

test("a launcher that stays silent holds the menu only for its first question", { timeout: 5000 }, async () => {
    const disk = { stages: [], starts: 0, year: 2024, pending: null, busy: () => true };
    const p = page(disk);
    await p.picker.guard();
    p.Engine.sendEvent("ContinueGame");
    await new Promise((r) => setTimeout(r, 300));
    assert.deepStrictEqual(opened(p.sent), ["ContinueGame"]);
    disk.busy = null;
});

test("a start the launcher tells of after Continue went on is left for the hub", { timeout: 10000 }, async () => {
    const disk = waitingFor("born-start");
    disk.busy = () => true;
    const p = page(disk);
    await p.picker.guard();
    await p.install();
    p.Engine.sendEvent("ContinueGame");
    await settle();
    disk.busy = null;
    await p.career.waitingStart();
    for (let i = 0; i < 80 && !opened(p.sent).length; i++)
        await new Promise((r) => setTimeout(r, 100));
    await settle();
    assert.strictEqual(disk.starts, 0, "the save being opened is not written to");
    assert.deepStrictEqual(opened(p.sent), ["ContinueGame"]);
    assert.strictEqual(disk.pending.stage, "born-start", "the hub finds it");
});

test("a season that didn't open is still reported when Continue is pressed before the picker is installed", async () => {
    const disk = waitingFor("born-load");
    const modules = later();
    const p = page(disk, { modules });
    await p.picker.guard();
    const installing = p.install();
    await settle();
    p.Engine.sendEvent("ContinueGame");
    await settle();
    assert.deepStrictEqual(opened(p.sent), ["ContinueGame"]);
    modules.resolve();
    await installing;
    await settle();
    assert.strictEqual(disk.pending.stage, "born-failed");
});

test("a start the launcher tells of late still runs when nothing else opens a career", { timeout: 10000 }, async () => {
    const disk = waitingFor("born-start");
    disk.busy = () => true;
    const p = page(disk);
    await p.picker.guard();
    await p.install();
    await settle();
    disk.busy = null;
    await p.career.waitingStart();
    await settle();
    assert.strictEqual(disk.starts, 1);
    assert.deepStrictEqual(opened(p.sent), ["LoadGame:save92"]);
});

test("a room asks a busy launcher again before it makes a second career, and refuses when it stays silent", { timeout: 5000 }, async (c) => {
    const disk = waitingFor("born-start");
    c.mock.timers.enable({ apis: ["setTimeout", "Date"], now: 1798007296000 });
    const run = async (promise) => {
        let done = null;
        promise.then((v) => { done = { v }; }, (e) => { done = { e }; });
        for (let i = 0; i < 200 && !done; i++) {
            c.mock.timers.tick(250);
            await new Promise((r) => setImmediate(r));
        }
        return done;
    };
    const free = Date.now() + 5000;
    disk.busy = () => Date.now() < free;
    const late = await run(page(disk).career.seasonFlow());
    assert.strictEqual(late.v.state, "running");
    disk.busy = () => true;
    const never = await run(page(disk).career.seasonFlow());
    assert.match(never.e.message, /didn't say whether a season/);
});

test("a start is reported too when its season was the only one", { timeout: 5000 }, async () => {
    const disk = waitingFor("born-start");
    const p = page(disk, { types: [] });
    const running = await p.career.seasonFlow();
    await p.install();
    await settle();
    assert.match((await running.ended).why, /no season is on/);
    assert.strictEqual(disk.starts, 0);
});

test("a start whose season isn't on in this game is reported instead of left waiting", { timeout: 5000 }, async () => {
    const disk = waitingFor("born-start", { career: "gone/2014" });
    const p = page(disk);
    await p.picker.guard();
    const running = await p.career.seasonFlow();
    await p.install();
    await settle();
    assert.match((await running.ended).why, /isn't on in this game/);
    assert.deepStrictEqual(disk.stages, ["born-failed", null]);
    assert.deepStrictEqual(opened(p.sent), []);
});

test("opening another career from the menu ends the wait for one that was left before its first save", { timeout: 5000 }, async () => {
    for (const event of [["LoadGame", "save4"], ["ContinueGame"], ["StartScenario", 2]]) {
        const disk = waitingFor("created", { slot: null });
        const p = page(disk);
        await p.picker.guard();
        await p.install();
        await settle();
        assert.strictEqual(disk.pending.stage, "created", "the menu alone leaves it");
        p.Engine.sendEvent(...event);
        await settle();
        assert.strictEqual(disk.pending, null, event[0]);
    }
});
