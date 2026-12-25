"use strict";
const test = require("node:test");
const assert = require("node:assert");
const fs = require("node:fs");
const path = require("node:path");

const TYPE = { id: "swofty.f1m-seasons-2021/2021", addon: "swofty.f1m-seasons-2021", addonName: "Seasons 2021", key: "2021", name: "2021 Season", year: 2021 };

function saveSlot(slotName, modificationTime = 1, ageSeconds = 0) {
    return { slotName, modificationTime, mtime: Math.floor(Date.now() / 1000) - ageSeconds };
}

function rig(over) {
    const o = over || {};
    const state = { pending: null, saves: {}, of: {}, events: [], puts: [], playerTeam: 3, newSave: true };
    const http = {
        request: (method, url, body) => {
            const route = url.replace("http://bridge", "");
            const reply = (status, json) => Promise.resolve({ status, json });
            if (route === "/pending" && method === "GET")
                return reply(200, state.pending);
            if (route === "/pending") {
                const doc = JSON.parse(body);
                state.puts.push(doc);
                state.pending = doc.career === null ? null : doc;
                return reply(200, doc);
            }
            if (route.indexOf("/of?slot=") === 0) {
                const slot = decodeURIComponent(route.slice("/of?slot=".length));
                return state.of[slot] ? reply(200, state.of[slot]) : reply(404, null);
            }
            if (route.indexOf("/mtime?slot=") === 0) {
                const slot = decodeURIComponent(route.slice("/mtime?slot=".length));
                return reply(200, { mtime: state.saves[slot]?.mtime ?? null });
            }
            if (route === "/start") {
                state.started = JSON.parse(body);
                if (!o.startFails)
                    state.of[state.started.slot] = { career: state.started.career, year: TYPE.year };
                return o.startFails ? reply(500, { error: "no" }) : reply(200, { ok: true, slot: state.started.slot });
            }
            return reply(404, null);
        },
        failure: (r) => new Error("bridge " + r.status),
        stats: () => ({ waiting: 0, active: 0 }),
    };
    const Engine = {
        sendEvent: (name, arg) => {
            state.events.push(arg === undefined ? name : [name, arg]);
            if (name === "QuitGame" && o.quitThrows)
                throw new Error("the page is closing");
            if (name === "NewSave" && state.newSave) {
                if (o.onNewSave)
                    o.onNewSave(state.saves);
                else
                    state.saves.save9 = saveSlot("save9");
            }
        },
    };
    const game = { loadAll: () => Promise.resolve({ "common/core/Engine": Engine, "project/utils/FrontendNavigation": null, "project/data/FrontendScreens": null }) };
    const data = {
        children: () => Object.keys(state.saves),
        get: (p, prop, dflt) => {
            if (p.length === 1 && p[0] === "Teams")
                return state.playerTeam;
            const slot = state.saves[p[2]];
            return slot && prop in slot ? slot[prop] : dflt;
        },
        getMany: (ctx, props) => Object.fromEntries(props.map((prop) => [prop, undefined])),
        raw: () => null,
    };
    const log = { core: { info() {}, warn() {}, error() {} } };
    let exported = null;
    const quiet = {};
    new Function("define", fs.readFileSync(path.join(__dirname, "..", "core", "lib", "quiet.js"), "utf8"))((deps, factory) => factory(null, quiet, log));
    const define = (deps, factory) => { exported = {}; factory(null, exported, log, quiet, http, game, data); };
    new Function("define", fs.readFileSync(path.join(__dirname, "..", "core", "std", "career.js"), "utf8"))(define);
    const emitted = [];
    exported.setup({ bridge: { career: "http://bridge" }, careers: [TYPE], records: {} }, { emit: (n, v) => emitted.push([n, v]) });
    return { career: exported, state, emitted };
}

test("a season career saved at the first hub reports the slot as not yet seasoned and quits to the menu", async () => {
    const { career, state } = rig();
    state.pending = { career: TYPE.id, team: 3, slot: null, stage: "created" };
    await career.resumeCreated();
    assert.deepStrictEqual(await career.created(), { slot: "save9", career: TYPE.id, seasoned: false });
    assert.strictEqual(state.pending.stage, career.BORN.QUIT);
    assert.strictEqual(state.pending.slot, "save9");
    for (let i = 0; i < 120 && !state.events.includes("QuitGame"); i++)
        await new Promise((resolve) => setTimeout(resolve, 100));
    assert.ok(state.events.includes("QuitGame"));
});

async function tick(c, ms) {
    for (let elapsed = 0; elapsed < ms; elapsed += 250) {
        c.mock.timers.tick(250);
        await new Promise((resolve) => setImmediate(resolve));
    }
}

test("a season career waits for a new save when an old slot reappears first", { timeout: 1000 }, async (c) => {
    c.mock.timers.enable({ apis: ["setTimeout", "Date"], now: Date.UTC(2026, 11, 17, 7, 57) });
    const { career, state } = rig({
        onNewSave(saves) {
            saves.save56 = saveSlot("save56", [0, 0, 0, 0, 17, 12, 2026], 32);
            setTimeout(() => { saves.save60 = saveSlot("save60"); }, 3500);
        },
    });
    state.pending = { career: TYPE.id, team: 3, slot: null, stage: "created" };
    const creating = career.resumeCreated();
    await tick(c, 10000);
    await creating;
    assert.deepStrictEqual(await career.created(), { slot: "save60", career: TYPE.id, seasoned: false });
    assert.strictEqual(state.pending.slot, "save60");
});

test("a first career can select a new slot without a save-list timestamp", { timeout: 1000 }, async (c) => {
    c.mock.timers.enable({ apis: ["setTimeout", "Date"], now: Date.UTC(2026, 11, 17, 7, 57) });
    const { career, state } = rig({
        onNewSave(saves) {
            saves.save1 = saveSlot("save1", null);
        },
    });
    state.pending = { career: TYPE.id, team: 3, slot: null, stage: "created" };
    const creating = career.resumeCreated();
    await tick(c, 10000);
    await creating;
    assert.strictEqual((await career.created()).slot, "save1");
});

test("a changed autosave can be selected when its file has just been written", { timeout: 1000 }, async (c) => {
    c.mock.timers.enable({ apis: ["setTimeout", "Date"], now: Date.UTC(2026, 11, 17, 7, 57) });
    const { career, state } = rig({
        onNewSave(saves) {
            saves.autoSave = saveSlot("autoSave", 2);
        },
    });
    state.saves.autoSave = saveSlot("autoSave", 1, 32);
    state.pending = { career: TYPE.id, team: 3, slot: null, stage: "created" };
    const creating = career.resumeCreated();
    await tick(c, 10000);
    await creating;
    assert.strictEqual((await career.created()).slot, "autoSave");
});

test("a stale save alone never starts the season conversion", { timeout: 1000 }, async (c) => {
    c.mock.timers.enable({ apis: ["setTimeout", "Date"], now: Date.UTC(2026, 11, 17, 7, 57) });
    const { career, state } = rig({
        onNewSave(saves) {
            saves.save56 = saveSlot("save56", null, 32);
        },
    });
    state.pending = { career: TYPE.id, team: 3, slot: null, stage: "created" };
    const creating = career.resumeCreated();
    await tick(c, 40000);
    await creating;
    await assert.rejects(career.created(), /Couldn't find the saved career/);
    assert.ok(state.events.includes("NewSave"));
    assert.ok(!state.events.includes("QuitGame"));
    assert.strictEqual(state.pending, null);
});

test("a stock career saved at the hub is final at once", async () => {
    const { career, state } = rig();
    state.pending = { career: "stock", team: 3, slot: null, stage: "created" };
    await career.resumeCreated();
    assert.deepStrictEqual(await career.created(), { slot: "save9", career: "stock", seasoned: true });
    assert.strictEqual(state.pending, null);
    assert.ok(!state.events.includes("QuitGame"));
});

test("the hub after the season load reports the season-applied slot once the save says so", async () => {
    const { career, state, emitted } = rig();
    state.pending = { career: TYPE.id, team: 3, slot: "save9", stage: career.BORN.LOADED };
    state.of.save9 = { career: TYPE.id, year: 2021 };
    await career.resumeCreated();
    assert.deepStrictEqual(await career.created(), { slot: "save9", career: TYPE.id, seasoned: true });
    assert.strictEqual(state.pending, null);
    assert.strictEqual(emitted.filter((e) => e[0] === "career.created").length, 1);
});

test("a hub whose save is not the season fails instead of reporting it", async () => {
    const { career, state } = rig();
    state.pending = { career: TYPE.id, team: 3, slot: "save9", stage: career.BORN.LOAD };
    state.of.save9 = { career: "stock", year: 2024 };
    await career.resumeCreated();
    await assert.rejects(career.created(), /not the 2021 season/);
    assert.strictEqual(state.pending, null);
});

test("seasonFlow tells a running season flow from none and hands a failure over once", async () => {
    const { career, state } = rig();
    assert.deepStrictEqual(await career.seasonFlow(), { state: "none" });
    state.pending = { career: TYPE.id, team: 3, slot: "save9", stage: career.BORN.START };
    const running = await career.seasonFlow();
    assert.deepStrictEqual([running.state, running.stage], ["running", career.BORN.START]);
    state.pending = { career: TYPE.id, team: 3, slot: "save9", stage: career.BORN.FAILED, why: "no hub" };
    assert.deepStrictEqual(await career.seasonFlow(), { state: "failed", why: "no hub" });
    assert.deepStrictEqual(await career.seasonFlow(), { state: "none" });
});

test("a born season start runs start then load and leaves the loaded stage for the hub", async () => {
    const { career, state } = rig();
    await career.runStart(TYPE, { team: 3, slot: "save9", from: 1, born: true, show: false });
    assert.deepStrictEqual(state.puts.map((p) => p.stage), [career.BORN.START, career.BORN.LOAD, career.BORN.LOADED]);
    assert.deepStrictEqual(state.started, { career: TYPE.id, slot: "save9" });
    assert.ok(state.events.some((e) => Array.isArray(e) && e[0] === "LoadGame" && e[1] === "save9"));
    assert.strictEqual(state.pending.slot, "save9");
});

test("a born season start that fails leaves the failure for the main menu", async () => {
    const { career, state } = rig({ startFails: true });
    await assert.rejects(career.runStart(TYPE, { team: 3, slot: "save9", from: 1, born: true, show: false }));
    assert.strictEqual(state.pending.stage, career.BORN.FAILED);
    assert.ok(state.pending.why);
});

test("who asked at the menu while the season start ran hears that it failed, once", async () => {
    const { career, state } = rig({ startFails: true });
    state.pending = { career: TYPE.id, team: 3, slot: "save9", stage: career.BORN.START };
    const running = await career.seasonFlow();
    await assert.rejects(career.runStart(TYPE, { team: 3, slot: "save9", from: 1, born: true, show: false }));
    assert.deepStrictEqual(await running.ended, { state: "failed", why: "bridge 500" });
    assert.deepStrictEqual(await career.seasonFlow(), { state: "none" });
});

for (const stage of ["born-quit", "born-start"])
    test("a hub reached at " + stage + " goes back to the menu for the season, without saving and without a failure", { timeout: 1000 }, async (c) => {
        c.mock.timers.enable({ apis: ["setTimeout", "Date"], now: Date.UTC(2026, 11, 23, 6, 28) });
        const { career, state } = rig();
        state.pending = { career: TYPE.id, team: 3, slot: "save9", stage, since: 1798007277, why: null };
        state.of.save9 = { career: "stock", year: 2024 };
        const hub = career.resumeCreated();
        await tick(c, 3000);
        assert.strictEqual(state.pending.stage, career.BORN.START);
        assert.strictEqual(state.pending.since, 1798007277);
        assert.match(state.pending.why, /saved in save9, but it opened without its 2021 season/);
        if (stage === "born-start")
            assert.ok(!state.events.includes("QuitGame"), "the launcher is still writing the season");
        state.of.save9 = { career: TYPE.id, year: 2021 };
        await tick(c, 30000);
        await hub;
        assert.deepStrictEqual(await career.created(), { slot: "save9", career: TYPE.id, seasoned: false });
        assert.strictEqual(state.events.filter((e) => e === "QuitGame").length, 1);
        assert.ok(!state.events.includes("NewSave"));
        assert.strictEqual(state.pending.stage, career.BORN.START, "the main menu goes on from here");
    });

test("a hub that misses the season a second time fails, names the save and does not go round again", { timeout: 1000 }, async (c) => {
    c.mock.timers.enable({ apis: ["setTimeout", "Date"], now: Date.UTC(2026, 11, 23, 6, 28) });
    const { career, state } = rig();
    state.pending = { career: TYPE.id, team: 3, slot: "save9", stage: career.BORN.START, why: "it opened without its season" };
    await career.resumeCreated();
    await assert.rejects(career.created(), (e) => {
        assert.strictEqual(e.message, "the career is saved in save9, but it opened without its 2021 season");
        assert.strictEqual(e.step, "season");
        return true;
    });
    await tick(c, 60000);
    assert.deepStrictEqual(state.events, []);
    assert.strictEqual(state.pending, null);
});

test("a second try keeps its mark until the season is loaded", async () => {
    const { career, state } = rig();
    await career.runStart(TYPE, { team: 3, slot: "save9", from: 1, born: true, show: false, why: "missed" });
    assert.deepStrictEqual(state.puts.map((p) => [p.stage, p.why]), [[career.BORN.START, "missed"], [career.BORN.LOAD, "missed"], [career.BORN.LOADED, null]]);
});

test("a plain season start still clears the pending state", async () => {
    const { career, state } = rig();
    await career.runStart(TYPE, { team: 3, slot: "save9", from: 1, show: false });
    assert.deepStrictEqual(state.puts.map((p) => p.stage), ["start", "load", null]);
    assert.strictEqual(state.pending, null);
});

test("a record can ask for a table of the loaded save", async () => {
    const { career, state } = rig();
    const when = { career: TYPE.key, save_has: "Custom_SW_Juniors" };
    state.of.old = { career: TYPE.id, year: TYPE.year };
    state.of.new = { career: TYPE.id, year: TYPE.year, has: ["Custom_SW_Juniors"] };
    await career.resolveLoaded("old");
    assert.strictEqual(career.holds(when, TYPE.addon), false);
    await career.resolveLoaded("new");
    assert.strictEqual(career.holds(when, TYPE.addon), true);
});

function coverOf(career) {
    const seen = [];
    career.registerCover({ show: (year, step) => seen.push(["show", year, step]), hide: () => seen.push(["hide"]) });
    return seen;
}

test("the first hub of a season career is covered until it quits, a stock career's never is", async () => {
    const season = rig();
    const seen = coverOf(season.career);
    season.state.pending = { career: TYPE.id, team: 3, slot: null, stage: "created" };
    await season.career.resumeCreated();
    assert.deepStrictEqual(seen, [["show", 2021, "Saving the new career first"]]);

    const stock = rig();
    const none = coverOf(stock.career);
    stock.state.pending = { career: "stock", team: 3, slot: null, stage: "created" };
    await stock.career.resumeCreated();
    assert.deepStrictEqual(none, []);
});

test("the cover comes off when the new career can't be saved", { timeout: 5000 }, async (c) => {
    c.mock.timers.enable({ apis: ["setTimeout", "Date"], now: Date.UTC(2026, 11, 24, 3, 0) });
    const { career, state } = rig();
    const seen = coverOf(career);
    state.newSave = false;
    state.pending = { career: TYPE.id, team: 3, slot: null, stage: "created" };
    let done = false;
    const creating = career.resumeCreated().then(() => { done = true; });
    for (let i = 0; i < 40 && !done; i++)
        await tick(c, 10000);
    await creating;
    await assert.rejects(career.created());
    assert.strictEqual(seen[0][0], "show");
    assert.strictEqual(seen[seen.length - 1][0], "hide");
});

test("the cover draws the season's year, holds the keys and takes itself off after its cap", async (c) => {
    c.mock.timers.enable({ apis: ["setTimeout"] });
    const node = () => ({ kids: [], parentNode: null, appendChild(k) { this.kids.push(k); k.parentNode = this; }, removeChild(k) { this.kids.splice(this.kids.indexOf(k), 1); k.parentNode = null; } });
    const document = { body: node(), createElement: node };
    const held = [];
    const input = { onShouldBlockInput: { add: (f) => held.push(f), remove: (f) => held.splice(held.indexOf(f), 1) } };
    const building = {};
    new Function("define", "document", fs.readFileSync(path.join(__dirname, "..", "core", "std", "building.js"), "utf8"))((deps, factory) => factory(null, building, { core: { warn() {} } }, { load: () => Promise.resolve(input) }), document);
    const soon = () => new Promise((resolve) => setImmediate(resolve));
    building.show(2017, "Saving the new career first");
    building.show(2017, "Saving the new career first");
    await soon();
    assert.strictEqual(document.body.kids.length, 1);
    assert.deepStrictEqual(document.body.kids[0].kids.map((k) => k.textContent), ["Building your 2017 season", "Saving the new career first"]);
    assert.strictEqual(held.length, 1);
    assert.strictEqual(held[0]({ inputName: "Continue" }), true);
    c.mock.timers.tick(building.CAP_MS);
    assert.strictEqual(document.body.kids.length, 0);
    assert.strictEqual(held.length, 0);
    building.show(2017, "Saving the new career first");
    building.hide();
    await soon();
    assert.strictEqual(held.length, 0, "a cover taken off before the game's input is there never holds the keys");
});

test("a room's career, one opened again and one coming back with its season are never covered", async () => {
    const born = [
        null,
        { career: TYPE.id, team: 3, slot: "save9", stage: "born-load" },
        { career: TYPE.id, team: 3, slot: "save9", stage: "born-loaded" },
        { career: "not.installed/2030", team: 3, slot: null, stage: "created" },
    ];
    for (const pending of born) {
        const { career, state } = rig();
        const seen = coverOf(career);
        state.of.save9 = { career: TYPE.id, year: TYPE.year };
        state.pending = pending;
        await career.resumeCreated();
        assert.deepStrictEqual(seen.filter((s) => s[0] === "show"), [], JSON.stringify(pending));
    }
});

test("the cover comes off when the game refuses to quit to the menu", async () => {
    const { career, state } = rig({ quitThrows: true });
    const seen = coverOf(career);
    state.pending = { career: TYPE.id, team: 3, slot: null, stage: "created" };
    await career.resumeCreated();
    for (let i = 0; i < 120 && seen.length < 2; i++)
        await new Promise((resolve) => setTimeout(resolve, 100));
    assert.deepStrictEqual(seen.map((s) => s[0]), ["show", "hide"]);
});

test("the cover stays below our own windows and notices", () => {
    const css = (name) => fs.readFileSync(path.join(__dirname, "..", "core", "css", name), "utf8");
    const layer = (text, rule) => Number(new RegExp("\\." + rule + " \\{[^}]*z-index: (\\d+)").exec(text)[1]);
    const cover = layer(css("core.css"), "swofty-building");
    assert.ok(cover < layer(css("core.css"), "swofty-root"));
    assert.ok(cover < layer(css("picker.css"), "swofty-notice-root"));
});

test("a new career left before its first save is forgotten when another is opened, any later stage is kept", async () => {
    for (const [stage, kept] of [["created", false], ["born-quit", true], ["born-load", true]]) {
        const { career, state } = rig();
        state.pending = { career: TYPE.id, team: 3, slot: null, stage };
        await career.forgetCreated();
        assert.strictEqual(state.pending !== null, kept, stage);
    }
});
