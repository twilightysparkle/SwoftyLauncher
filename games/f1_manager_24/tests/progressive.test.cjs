"use strict";
const test = require("node:test");
const assert = require("node:assert");
const fs = require("node:fs");
const path = require("node:path");

const CORE = path.join(__dirname, "..", "core");

function define(file, lookup) {
    let deps = null;
    let factory = null;
    new Function("define", fs.readFileSync(path.join(CORE, file), "utf8"))((d, f) => { deps = d; factory = f; });
    const exports = {};
    factory.apply(null, deps.map((d) => (d === "exports" ? exports : d === "require" ? () => ({}) : lookup[d])));
    return exports;
}

function load(reply) {
    const log = { core: { info() {}, warn() {}, error() {}, debug() {} }, flush: () => Promise.resolve() };
    const http = {
        stats: () => ({ waiting: 0, active: 0 }),
        failure: (r) => Object.assign(new Error("HTTP " + r.status), { status: r.status }),
        request: () => Promise.resolve({ status: 200, json: reply }),
    };
    const quiet = define("lib/quiet.js", { "./log": log });
    const career = define("std/career.js", { "../lib/log": log, "../lib/quiet": quiet, "../lib/http": http, "../lib/game": { loadAll: () => Promise.resolve({}) }, "../lib/data": { get: () => undefined, getMany: () => ({}), children: () => [] } });
    career.setup({ bridge: { career: "http://127.0.0.1:1/career" }, careers: [{ id: "a/2022", addon: "a", key: "2022", name: "2022 season", year: 2022 }], records: { "car.look": [] } }, { emit() {} });
    const progressive = define("std/progressive.js", { "../lib/log": log, "../lib/game": { loadAll: () => Promise.resolve({}) }, "./career": career });
    return { career, progressive };
}

test("the dialog is due only when the game's season is past the marker year of a progressive career", () => {
    const p = load({}).progressive;
    const marker = { start: 2022, year: 2022, settings: {}, applied: 2022 };
    assert.strictEqual(p.target(marker, 2023), 2023);
    assert.strictEqual(p.target(marker, 2022), null);
    assert.strictEqual(p.target(marker, null), null);
    assert.strictEqual(p.target(null, 2023), null);
});

test("nothing is due past the career's end year", () => {
    const p = load({}).progressive;
    assert.strictEqual(p.target({ start: 2022, year: 2026, settings: { end_year: 2026 } }, 2027), null);
    assert.strictEqual(p.target({ start: 2022, year: 2025, settings: { end_year: 2026 } }, 2026), 2026);
});

test("the message is the plain notice", () => {
    const p = load({}).progressive;
    assert.strictEqual(p.message(2023), "New season: your Progressive career moves to 2023. Save, close the game and press Play in Swofty Launcher to load the 2023 season.");
});

test("a career/of reply with a progressive marker is read, a reply without it leaves the module inert", async () => {
    const on = load({ career: "a/2022", year: 2022, progressive: { start: 2022, settings: { end_year: 2026 }, applied: 2022 } });
    await on.career.resolveLoaded(null);
    assert.deepStrictEqual(JSON.parse(JSON.stringify(on.career.progressive())), { year: 2022, start: 2022, settings: { end_year: 2026 }, applied: 2022 });
    const str = load({ career: "a/2022", year: 2022, progressive: JSON.stringify({ start: 2020, settings: {}, applied: null }) });
    await str.career.resolveLoaded(null);
    assert.strictEqual(str.career.progressive().start, 2020);
    const off = load({ career: "a/2022", year: 2022 });
    await off.career.resolveLoaded(null);
    assert.strictEqual(off.career.progressive(), null);
    const stock = load({ career: "stock", year: 2024, progressive: { start: 2022 } });
    await stock.career.resolveLoaded(null);
    assert.strictEqual(stock.career.progressive(), null);
});

test("the save list lookup carries the marker for the Progressive line", async () => {
    const t = load({ career: "a/2022", year: 2023, progressive: { start: 2021, settings: {}, applied: 2023 } });
    const info = await t.career.lookup("slot1");
    assert.strictEqual(info.progressive.start, 2021);
    assert.strictEqual(info.year, 2023);
});

test("a progressive career in the game's own 2024, which no type lists, keeps its marker", async () => {
    const t = load({ career: "swofty.f1m-seasons-2024/2024", year: 2024, moved: [[5, 30001]], progressive: { start: 2023, settings: { end_year: "2026.0" }, applied: 2024 } });
    await t.career.resolveLoaded(null);
    assert.strictEqual(t.career.progressive().year, 2024);
    assert.strictEqual(t.progressive.target(t.career.progressive(), 2025), 2025);
    assert.deepStrictEqual(JSON.parse(JSON.stringify(t.career.movedStaff())), [[5, 30001]]);
    assert.strictEqual(t.career.current().stock, true);
});
