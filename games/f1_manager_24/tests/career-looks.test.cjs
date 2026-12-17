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
