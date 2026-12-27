"use strict";
const test = require("node:test");
const assert = require("node:assert");
const fs = require("node:fs");
const path = require("node:path");

const CAREER = path.join(__dirname, "..", "core", "std", "career.js");
const QUIET = path.join(__dirname, "..", "core", "lib", "quiet.js");

function define(file, lookup) {
    let deps = null;
    let factory = null;
    new Function("define", fs.readFileSync(file, "utf8"))((d, f) => { deps = d; factory = f; });
    const exports = {};
    factory.apply(null, deps.map((d) => (d === "exports" ? exports : d === "require" ? () => ({}) : lookup[d])));
    return exports;
}

function load() {
    const log = { core: { info() {}, warn() {}, error() {}, debug() {} }, flush: () => Promise.resolve() };
    const calls = [];
    const http = {
        stats: () => ({ waiting: 0, active: 0 }),
        failure: (r) => Object.assign(new Error("HTTP " + r.status), { status: r.status }),
        request: () => Promise.resolve({ status: 200, json: { career: "a/2023", year: 2023 } }),
    };
    const quiet = define(QUIET, { "./log": log });
    const career = define(CAREER, { "../lib/log": log, "../lib/quiet": quiet, "../lib/http": http, "../lib/game": { loadAll: () => Promise.resolve({}) }, "../lib/data": { get: () => undefined, getMany: () => ({}), children: () => [] } });
    const looks = [{ addon: "a", key: "2023", when: { career: "a/2023" }, data: { set: "s2023", writes: [{ class: "CarActor", property: "CarDataAsset", asset: "/Game/Swofty/Seasons/2023/Cars/DA.DA" }] } }];
    career.setup({ bridge: { career: "http://127.0.0.1:1/career" }, careers: [{ id: "a/2023", addon: "a", key: "2023", name: "2023", year: 2023 }], records: { "car.look": looks } }, { emit() {} });
    career.setNative({ ready: Promise.resolve(true), call: (cap, method, args) => { calls.push({ cap, method, args }); return Promise.resolve({ status: "ok", reason: null, result: null }); } });
    return { career, calls };
}

test("a season's look set follows the game so a reload of the car classes after the menu write keeps it", async () => {
    const t = load();
    const applied = await t.career.applyLooks(t.career.find("a/2023"));
    assert.strictEqual(applied, true);
    assert.strictEqual(t.calls.length, 1);
    assert.strictEqual(t.calls[0].cap, "career.looks");
    assert.strictEqual(t.calls[0].method, "set");
    assert.strictEqual(t.calls[0].args.follow, true);
    assert.strictEqual(t.calls[0].args.set, "s2023");
    assert.strictEqual(t.calls[0].args.writes.length, 1);
});

test("the stock career gets no look set", async () => {
    const t = load();
    assert.strictEqual(await t.career.applyLooks(t.career.find("stock")), false);
    assert.strictEqual(t.calls.length, 0);
});

const TYPES = ["2020", "2022", "2025", "2026"].map((y) => ({ id: "s/" + y, addon: "s", key: y, name: y + " season", year: Number(y) }));

function loadMounted(mounted, scoped) {
    const t = load();
    const sets = scoped.map((y) => ({ addon: "s", set: "cars" + y, career: y }));
    t.career.setup({ look: mounted, look_sets: sets, bridge: { career: "http://127.0.0.1:1/career" }, careers: TYPES, records: { "car.look": [] } }, { emit() {} });
    return t.career;
}

function warns(mounted, scoped, career) {
    const c = loadMounted(mounted, scoped);
    return c.lookMismatch(c.find(career));
}

test("2025 mounted and a 2022 career warns, naming both", () => {
    const text = warns("s/2025", ["2025", "2026"], "s/2022");
    assert.ok(text.includes("2022 season cars") && text.includes("2025 season cars were loaded when you pressed Play"), text);
    assert.ok(text.includes("press Play again"), text);
});

test("a new career asks to save it, close the game and press Play once it is created", () => {
    const c = loadMounted("s/2025", ["2025", "2026"]);
    const text = c.lookMismatch(c.find("s/2022"), { creating: true });
    assert.ok(text.includes("2022 season cars") && text.includes("close the game and press Play in the launcher again"), text);
    assert.ok(!text.includes("start again") && !text.includes("were loaded"), text);
});

test("2025 mounted and a stock career warns", () => {
    assert.ok(warns("s/2025", ["2025", "2026"], "stock").includes("F1 Manager 2024 cars"));
});

test("nothing scoped mounted and a 2020 career with 2022 newest does not warn", () => {
    assert.strictEqual(warns("s/2022", ["2025", "2026"], "s/2020"), null);
});

test("2026 mounted and a 2025 career warns", () => {
    assert.ok(warns("s/2026", ["2025", "2026"], "s/2025").includes("2025 season cars, but the 2026 season cars"));
});

test("nothing scoped mounted and a 2025 career warns, saying stock cars were loaded", () => {
    assert.ok(warns("s/2022", ["2025", "2026"], "s/2025").includes("the F1 Manager 2024 cars were loaded"));
    assert.ok(warns("stock", ["2025", "2026"], "s/2025").includes("the F1 Manager 2024 cars were loaded"));
});

test("the look Play mounted, no scoped sets, or no look at all raises nothing", () => {
    assert.strictEqual(warns("s/2025", ["2025", "2026"], "s/2025"), null);
    assert.strictEqual(warns("stock", ["2025", "2026"], "stock"), null);
    assert.strictEqual(warns("s/2025", [], "s/2022"), null);
    assert.strictEqual(warns(undefined, ["2025"], "s/2022"), null);
});

test("the load waits on the dialog for as long as the player stays on it, then sends the event and holds the polls again", async () => {
    const sent = [];
    const log = { core: { info() {}, warn() {}, error() {}, debug() {} }, flush: () => Promise.resolve() };
    const quiet = define(QUIET, { "./log": log });
    const http = { stats: () => ({}), failure: (r) => new Error("HTTP " + r.status), request: () => Promise.resolve({ status: 200, json: { career: "s/2022", year: 2022 } }) };
    const game = { loadAll: () => Promise.resolve({ "common/core/Engine": { sendEvent: (...a) => sent.push(a) }, "project/utils/FrontendNavigation": {}, "project/data/FrontendScreens": {} }) };
    const career = define(CAREER, { "../lib/log": log, "../lib/quiet": quiet, "../lib/http": http, "../lib/game": game, "../lib/data": { get: () => undefined, getMany: () => ({}), children: () => [] } });
    career.setup({ look: "s/2025", look_sets: [{ addon: "s", set: "c25", career: "2025" }], bridge: { career: "http://127.0.0.1:1/career" }, careers: TYPES, records: { "car.look": [] } }, { emit() {} });
    let after = null;
    let shown = null;
    career.registerUi({ blocked: (title, message, then) => { shown = { title, message }; after = then; } });
    await career.load("save2");
    assert.ok(shown && shown.message.includes("2022 season cars"), "the dialog names the career");
    assert.strictEqual(sent.length, 0, "nothing is sent before OK");
    assert.strictEqual(quiet.held(), false, "no poll hold runs out while the dialog is open");
    await new Promise((resolve) => setTimeout(resolve, 50));
    assert.strictEqual(sent.length, 0);
    after();
    assert.deepStrictEqual(sent, [["LoadGame", "save2"]]);
    assert.strictEqual(quiet.held(), true, "the load holds the polls again from OK");
});

test("a saved career of a closed type loads as that type, with its looks", async () => {
    const sent = [];
    const log = { core: { info() {}, warn() {}, error() {}, debug() {} }, flush: () => Promise.resolve() };
    const quiet = define(QUIET, { "./log": log });
    const http = { stats: () => ({}), failure: (r) => new Error("HTTP " + r.status), request: () => Promise.resolve({ status: 200, json: { career: "s/2022", year: 2022 } }) };
    const game = { loadAll: () => Promise.resolve({ "common/core/Engine": { sendEvent: (...a) => sent.push(a) }, "project/utils/FrontendNavigation": {}, "project/data/FrontendScreens": {} }) };
    const career = define(CAREER, { "../lib/log": log, "../lib/quiet": quiet, "../lib/http": http, "../lib/game": game, "../lib/data": { get: () => undefined, getMany: () => ({}), children: () => [] } });
    const looks = [{ addon: "s", key: "2022", when: { career: "s/2022" }, data: { set: "s2022", writes: [{ class: "CarActor", property: "CarDataAsset", asset: "/Game/A.A" }] } }];
    career.setup({ bridge: { career: "http://127.0.0.1:1/career" }, careers: TYPES.map((t) => Object.assign({ closed: true }, t)), records: { "car.look": looks } }, { emit() {} });
    const calls = [];
    career.setNative({ ready: Promise.resolve(true), call: (cap, method, args) => { calls.push(args.set); return Promise.resolve({ status: "ok", reason: null, result: null }); } });
    await career.load("save2");
    assert.deepStrictEqual(sent, [["LoadGame", "save2"]]);
    assert.strictEqual(career.current().id, "s/2022");
    assert.ok(calls.includes("s2022"));
});

function slowNative(answer, options) {
    const o = options || {};
    const sent = [];
    const order = [];
    const notices = [];
    let state = o.state || "open";
    const log = { core: { info() {}, warn() {}, error() {}, debug() {} }, flush: () => Promise.resolve() };
    const quiet = define(QUIET, { "./log": log });
    const http = { stats: () => ({}), failure: (r) => new Error("HTTP " + r.status), request: () => Promise.resolve({ status: 200, json: { career: "s/2022", year: 2022 } }) };
    const engine = { sendEvent: (...a) => { sent.push(a); order.push("load"); } };
    const game = { loadAll: () => Promise.resolve({ "common/core/Engine": engine, "project/utils/FrontendNavigation": {}, "project/data/FrontendScreens": {} }) };
    const career = define(CAREER, { "../lib/log": log, "../lib/quiet": quiet, "../lib/http": http, "../lib/game": game, "../lib/data": { get: () => undefined, getMany: () => ({}), children: () => [] } });
    const looks = [{ addon: "s", key: "2022", when: { career: "s/2022" }, data: { set: "s2022", writes: [{ class: "CarActor", property: "CarDataAsset", asset: "/Game/A.A" }] } }];
    career.setup({ bridge: { career: "http://127.0.0.1:1/career" }, careers: TYPES, records: { "car.look": looks } }, { emit() {} });
    career.registerUi({ opening: (on) => notices.push(on) });
    career.setNative({
        get ready() { state = o.state ? "probing" : "open"; return Promise.resolve(!o.state); },
        get state() { return state; },
        call: (cap, method) => new Promise((resolve) => setTimeout(() => { order.push(method); resolve({ status: "ok", reason: null, result: null }); }, answer)),
    });
    if (!o.off)
        career.waitForCars(true);
    return { career, sent, order, notices };
}

const pass = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

test("a load waits for season cars that take longer than five seconds, and says so meanwhile", async () => {
    const t = slowNative(5500);
    await t.career.load("save2");
    assert.deepStrictEqual(t.order, ["set", "load"]);
    assert.deepStrictEqual(t.notices, [true, false]);
});

test("a second press on the same save sends it once, and the next load works", async () => {
    const t = slowNative(50);
    await Promise.all([t.career.load("save2"), t.career.load("save2")]);
    assert.deepStrictEqual(t.sent, [["LoadGame", "save2"]]);
    await t.career.load("save3");
    assert.deepStrictEqual(t.sent[1], ["LoadGame", "save3"]);
});

test("the player's newer choice takes the place of a load that still waits", async () => {
    const t = slowNative(50);
    const first = assert.rejects(t.career.load("save2"), /given up/);
    await t.career.load("save3");
    await first;
    assert.deepStrictEqual(t.sent, [["LoadGame", "save3"]]);
});

test("a room's load is refused while another career is being opened, and just after it was", async () => {
    const t = slowNative(50);
    const player = t.career.load(null);
    await assert.rejects(t.career.load("save9", { show: false }), /Another career/);
    await player;
    await assert.rejects(t.career.load("save9", { show: false }), /Another career/);
    assert.deepStrictEqual(t.sent, [["ContinueGame"]]);
});

test("going back to the main menu gives a waiting load up and leaves the stock cars", async () => {
    const t = slowNative(80);
    const waiting = assert.rejects(t.career.load("save2"), /given up/);
    await pass(30);
    t.career.dropLoad();
    t.career.reset();
    await waiting;
    await pass(150);
    assert.strictEqual(t.sent.length, 0);
    assert.strictEqual(t.career.current().stock, true);
    assert.strictEqual(t.order[t.order.length - 1], "restore");
});

test("a room's load outlives a menu change and gets its season cars again", async () => {
    const t = slowNative(80);
    const room = t.career.load("save2", { show: false });
    await pass(30);
    t.career.dropLoad();
    t.career.reset();
    await room;
    assert.deepStrictEqual(t.order, ["set", "set", "load"]);
    assert.deepStrictEqual(t.sent, [["LoadGame", "save2"]]);
    assert.strictEqual(t.notices.length <= 1 && !t.notices.includes(true), true);
});

test("without a native side a load waits no longer than five seconds", async () => {
    const t = slowNative(60000, { state: "absent" });
    const started = Date.now();
    await t.career.load("save2");
    const took = Date.now() - started;
    assert.ok(took >= 4900 && took < 7000, took + " ms");
    assert.strictEqual(t.sent.length, 1);
});

test("a room's load is told at once, and as never sent, when the player starts something else", async () => {
    const t = slowNative(3000);
    const room = t.career.load("save2", { show: false });
    await pass(30);
    const started = Date.now();
    const gone = assert.rejects(room, (e) => e.notSent === true);
    t.career.dropLoad(true);
    await gone;
    assert.ok(Date.now() - started < 200);
    const own = t.career.load("save3");
    await assert.rejects(t.career.load("save2", { show: false }), (e) => e.notSent === true && /open the room's career again/.test(e.message));
    await own;
    assert.deepStrictEqual(t.sent, [["LoadGame", "save3"]]);
});

test("a load that was given up before the game was ready is not sent, and the next one is", async () => {
    const sent = [];
    const log = { core: { info() {}, warn() {}, error() {}, debug() {} }, flush: () => Promise.resolve() };
    const quiet = define(QUIET, { "./log": log });
    const http = { stats: () => ({}), failure: (r) => new Error("HTTP " + r.status), request: () => Promise.resolve({ status: 200, json: { career: null } }) };
    let ready = null;
    const game = { loadAll: () => new Promise((resolve) => { ready = () => resolve({ "common/core/Engine": { sendEvent: (...a) => sent.push(a) }, "project/utils/FrontendNavigation": {}, "project/data/FrontendScreens": {} }); }) };
    const career = define(CAREER, { "../lib/log": log, "../lib/quiet": quiet, "../lib/http": http, "../lib/game": game, "../lib/data": { get: () => undefined, getMany: () => ({}), children: () => [] } });
    career.setup({ bridge: { career: "http://127.0.0.1:1/career" }, careers: [], records: {} }, { emit() {} });
    let wanted = true;
    const first = career.load("save2", { show: false, wanted: () => wanted });
    await new Promise((resolve) => setImmediate(resolve));
    wanted = false;
    const second = career.load("save2", { show: false });
    await new Promise((resolve) => setImmediate(resolve));
    ready();
    await assert.rejects(first, /given up/);
    await second;
    assert.deepStrictEqual(sent, [["LoadGame", "save2"]]);
    assert.strictEqual(career.isOpening(), true, "the first one's end takes nothing from the second");
    assert.strictEqual(quiet.held(), true);
});

test("while loads don't wait for their season cars, one goes out after five seconds, says nothing and can't be dropped", async () => {
    const t = slowNative(8000, { off: true });
    const started = Date.now();
    const load = t.career.load("save2");
    await pass(30);
    assert.strictEqual(t.career.dropLoad(true), false);
    await load;
    const took = Date.now() - started;
    assert.ok(took >= 4900 && took < 7000, took + " ms");
    assert.deepStrictEqual(t.order, ["load"]);
    assert.deepStrictEqual(t.notices, []);
});

test("while loads wait for their season cars, one its caller gave up is not sent, and the next one of the same save is", async () => {
    const t = slowNative(50);
    let wanted = true;
    const first = assert.rejects(t.career.load("save2", { show: false, wanted: () => wanted }), /given up/);
    await pass(10);
    wanted = false;
    await t.career.load("save2", { show: false });
    await first;
    assert.deepStrictEqual(t.sent, [["LoadGame", "save2"]]);
    assert.strictEqual(t.career.isOpening(), true);
});

test("the player's press on the save a room is opening sends it once, even if the room gives it up", async () => {
    const t = slowNative(50);
    let wanted = true;
    const room = t.career.load("save2", { show: false, wanted: () => wanted });
    await pass(10);
    const player = t.career.load("save2");
    wanted = false;
    await Promise.all([room, player]);
    assert.deepStrictEqual(t.sent, [["LoadGame", "save2"]]);
});
