"use strict";
const test = require("node:test");
const assert = require("node:assert");
const fs = require("node:fs");
const path = require("node:path");

function load() {
    const file = path.join(__dirname, "..", "core", "std", "native.js");
    const log = { core: { info() {}, warn() {}, error() {}, debug() {} }, scoped: () => log.core };
    const sent = [];
    const socket = { send: (text) => sent.push(JSON.parse(text)), close() {}, bufferedAmount: 0 };
    const lookup = {
        "../lib/native": { connect: () => Promise.resolve({ socket, port: 1, hello: {} }), hello: () => Promise.resolve(null) },
        "../lib/log": log,
        "../lib/trigger": { watch: () => ({}), hooked: () => false },
    };
    let deps = null;
    let factory = null;
    new Function("define", fs.readFileSync(file, "utf8"))((d, f) => { deps = d; factory = f; });
    const native = {};
    factory.apply(null, deps.map((d) => (d === "exports" ? native : d === "require" ? () => ({}) : lookup[d])));
    return { native, sent };
}

test("the page's screen goes to the native side once there is a connection, and waits for none", async () => {
    const t = load();
    t.native.onConnection((c) => { if (c.state === "open") t.native.tell("screen", { id: "hub" }); });
    t.native.tell("screen", { id: "mainmenu" });
    assert.deepStrictEqual(t.sent.filter((m) => m.method === "screen"), []);
    await t.native.start({ keep: true });
    const calls = t.sent.filter((m) => m.method === "screen");
    assert.ok(calls.length >= 1);
    const last = calls[calls.length - 1];
    assert.deepStrictEqual({ addon: last.addon, capability: last.capability, args: last.args },
        { addon: "swofty.core", capability: "", args: { id: "hub" } });
    t.native.tell("screen", { id: "other" });
    assert.deepStrictEqual(t.sent[t.sent.length - 1].args, { id: "other" });
});

function define(file, lookup, globals) {
    let deps = null;
    let factory = null;
    const names = Object.keys(globals);
    new Function("define", ...names, fs.readFileSync(path.join(__dirname, "..", "core", file), "utf8"))((d, f) => { deps = d; factory = f; }, ...names.map((n) => globals[n]));
    const exports = {};
    factory.apply(null, deps.map((d) => (d === "exports" ? exports : d === "require" ? () => ({}) : lookup[d])));
    return exports;
}

const quietLog = { core: { info() {}, warn() {}, error() {}, debug() {} } };

test("every step from screen to screen is told, one that keeps the screen's name too", () => {
    const went = [];
    const window = { engine: { trigger: (name) => went.push(name) } };
    const trigger = define("lib/trigger.js", { "./log": quietLog }, { window });
    const screens = define("lib/screens.js", { "./trigger": trigger }, {});
    let told = 0;
    screens.onNavigate(() => told++);
    window.engine.trigger("ManagementScreenChanged", "Staff");
    window.engine.trigger("ManagementScreenChanged", "StaffMarket");
    window.engine.trigger("PlaySound", "click");
    window.engine.trigger("RaceViewChanged", "PitOptions");
    window.engine.trigger("FrontendScreenChanged", "Options");
    assert.strictEqual(told, 4);
    assert.strictEqual(went.length, 5);
});

test("the weekend's set-up screen is told once its view is drawn, and not under the options menu", () => {
    const shown = new Set([".RaceWeekend_root"]);
    const hidden = new Set();
    const document = { querySelector: (s) => (shown.has(s) ? { classList: { contains: (c) => c === "hidden" && hidden.has(s) } } : null) };
    const screens = define("lib/screens.js", { "./trigger": { watch: () => ({}) } }, { document });
    let weekend = "SessionOverview";
    const told = [];
    const teller = screens.teller(() => screens.nativeId(screens.detect(), weekend), (id) => told.push(id));
    teller.say();
    weekend = "PreSession";
    teller.say();
    assert.deepStrictEqual(told, ["other", "other"]);
    shown.add(".PreSessionView_root");
    teller.check();
    teller.check();
    assert.deepStrictEqual(told.splice(0), ["other", "other", "preparation"]);
    hidden.add(".RaceWeekend_root");
    teller.check();
    hidden.clear();
    teller.check();
    weekend = "CarSetup";
    teller.check();
    assert.deepStrictEqual(told.splice(0), ["other", "preparation", "other"]);
    weekend = "PreSession";
    shown.add(".RaceView_root");
    teller.check();
    assert.deepStrictEqual(told, ["weekend"]);
    assert.strictEqual(screens.nativeId(null, null), "other");
});

test("the weekend's overview is told once its view is drawn and the transition to it is over, a page of targets as what it is", () => {
    const shown = new Set([".RaceWeekend_root", ".RaceWeekend_transition"]);
    const document = { querySelector: (s) => (shown.has(s) ? { classList: { contains: () => false } } : null) };
    const screens = define("lib/screens.js", { "./trigger": { watch: () => ({}) } }, { document });
    const told = (weekend) => screens.nativeId(screens.detect(), weekend);
    assert.strictEqual(told("SessionOverview"), "other");
    shown.add(".SessionOverview_root");
    assert.strictEqual(told("SessionOverview"), "other");
    shown.delete(".RaceWeekend_transition");
    assert.strictEqual(told("SessionOverview"), "overview");
    for (const other of ["SimulatingSessions", "PostQualifyingSummary", "RaceIntroCinematics", "PostSessionConditionsRace", "PreSession", null])
        assert.strictEqual(told(other), "other");
    shown.clear();
    shown.add(".TeamManagement_root");
    assert.strictEqual(told(null), "hub");
});

test("a guest whose career waits reads what to do until the wait is over or the connection is gone", () => {
    const shown = [];
    const document = {
        createElement: () => ({ remove() { shown.splice(shown.indexOf(this), 1); } }),
        body: { appendChild: (e) => shown.push(e) },
    };
    const waiting = define("std/waiting.js", { "../lib/log": quietLog }, { document });
    let feed = null;
    let connection = null;
    waiting.install({ listen: (event, fn) => { assert.strictEqual(event, "career.load_waits"); feed = fn; }, onConnection: (fn) => { connection = fn; } });
    assert.strictEqual(shown.length, 0);
    feed({ waiting: true });
    feed({ waiting: true });
    assert.deepStrictEqual(shown.map((e) => e.textContent), ["Stay on the career home screen; the host's career loads in a moment."]);
    feed({ waiting: false });
    assert.strictEqual(shown.length, 0);
    feed({ waiting: true });
    connection({ state: "down" });
    assert.strictEqual(shown.length, 0);
});

test("a new day may come in under a page that only shows the career, with no dialog over it", () => {
    let dialog = false;
    const document = { querySelector: (s) => (s === ".Layer_background.darken" && dialog ? {} : null) };
    const screens = define("lib/screens.js", { "./trigger": { watch: () => ({}) } }, { document });
    for (const page of ["Dashboard", "Calendar", "Inbox", "Finances", "Standings"])
        assert.strictEqual(screens.free("hub", page), true, page);
    for (const page of ["ContractNegotiationRenewal", "CarsNewProject", "SponsorshipSelection", "TeamBranding", "WelcomeToNewSeason", null])
        assert.strictEqual(screens.free("hub", page), false, String(page));
    assert.strictEqual(screens.free("weekend", "Dashboard"), false);
    dialog = true;
    assert.strictEqual(screens.free("hub", "Dashboard"), false);
});

test("a day that waits for an open page says whose it is", () => {
    const shown = [];
    const document = {
        createElement: () => ({ remove() { shown.splice(shown.indexOf(this), 1); } }),
        body: { appendChild: (e) => shown.push(e) },
    };
    const waiting = define("std/waiting.js", { "../lib/log": quietLog }, { document });
    let feed = null;
    waiting.install({ listen: (event, fn) => { feed = fn; }, onConnection() {} });
    feed({ waiting: true, in_place: true, from: "Swofty" });
    assert.deepStrictEqual(shown.map((e) => e.textContent), ["New day from Swofty, close this to continue."]);
    feed({ waiting: false, in_place: true, from: "Swofty" });
    assert.strictEqual(shown.length, 0);
    feed({ waiting: true, in_place: true, from: "" });
    assert.deepStrictEqual(shown.map((e) => e.textContent), ["New day from the host, close this to continue."]);
});

test("a room's career that did not load is told with what to do, also when the core says it before the page is ready", async () => {
    const drawn = [];
    const document = { createElement: () => ({}), body: { appendChild() {} } };
    const game = {
        loadAll: (names) => Promise.resolve(Object.fromEntries(names.map((n) => [n, {
            ModalHorizontalDialogBox: "dialog", DefaultDialogButtons: {}, EDialogStatus: {}, VoltaLayerPriority: {}, VoltaModuleFocusPriority: {},
        }]))),
    };
    const unloaded = define("std/unloaded.js", { "../lib/log": quietLog, "../lib/game": game }, { document });
    const feeds = {};
    unloaded.listen({ listen: (event, fn) => { feeds[event] = fn; } });
    const feed = feeds["career.load_failed"];
    feed({ restored: false });
    const preact = { h: (type, props) => props, render: (props) => drawn.push(props) };
    assert.strictEqual(await unloaded.install({ modules: { preact } }), true);
    assert.strictEqual(drawn.pop().richDescription, unloaded.LOST);
    feed({ restored: true });
    const last = drawn.pop();
    assert.strictEqual(last.richDescription, unloaded.RESTORED);
    last.onDefaultOK();
    assert.strictEqual(drawn.pop(), null);
    feeds["career.no_backup"]({ addon: "you.swap", reason: "there is not enough free space on the disk" });
    const kept = drawn.pop();
    assert.strictEqual(kept.title, unloaded.NO_BACKUP_TITLE);
    assert.strictEqual(kept.richDescription, "you.swap wanted to put another career in. Your career stays as it is. The backup failed: there is not enough free space on the disk.");
});
