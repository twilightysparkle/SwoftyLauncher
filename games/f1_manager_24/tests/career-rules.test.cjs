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

function load(rules, lookup = { status: 200, json: {} }) {
    const log = { core: { info() {}, warn() {}, error() {}, debug() {} }, flush: () => Promise.resolve() };
    const calls = [];
    const http = {
        stats: () => ({ waiting: 0, active: 0 }),
        failure: (r) => Object.assign(new Error("HTTP " + r.status), { status: r.status }),
        request: () => Promise.resolve(lookup),
    };
    const quiet = define(QUIET, { "./log": log });
    const career = define(CAREER, { "../lib/log": log, "../lib/quiet": quiet, "../lib/http": http, "../lib/game": { loadAll: () => Promise.resolve({}) }, "../lib/data": { get: () => undefined, getMany: () => ({}), children: () => [] } });
    const types = ["2008", "2011"].map((y) => ({ id: "s/" + y, addon: "s", key: y, name: y, year: Number(y) }));
    career.setup({ bridge: { career: "http://127.0.0.1:1/career" }, careers: types, records: { "car.look": [], "race.rules": rules } }, { emit() {} });
    career.setNative({ ready: Promise.resolve(true), call: (cap, method, args) => { calls.push({ cap, method, args }); return Promise.resolve({ status: "ok", reason: null, result: null }); } });
    return { career, calls };
}

const RULES = [{ addon: "s", key: "2008", when: { career: "s/2008" }, data: { drs: false, ers: false } }];

test("a season with race rules sets them before the career loads", async () => {
    const t = load(RULES);
    assert.strictEqual(await t.career.applyLooks(t.career.find("s/2008")), false);
    assert.deepStrictEqual(t.calls.map((c) => [c.cap, c.method]), [["race.rules", "set"]]);
    assert.deepStrictEqual(t.calls[0].args, { drs: false, ers: false });
});

test("the rules are put back when a season without them loads, and again at the stock career", async () => {
    const t = load(RULES);
    await t.career.applyLooks(t.career.find("s/2008"));
    await t.career.applyLooks(t.career.find("s/2011"));
    assert.deepStrictEqual(t.calls.map((c) => c.method), ["set", "restore"]);
    await t.career.applyLooks(t.career.find("s/2011"));
    assert.strictEqual(t.calls.length, 2);
});

test("a rule that only turns DRS off leaves ERS as the game has it", async () => {
    const t = load([{ addon: "s", key: "2008", when: { career: "s/2008" }, data: { drs: false } }]);
    await t.career.applyLooks(t.career.find("s/2008"));
    assert.deepStrictEqual(t.calls[0].args, { drs: false, ers: true });
});

test("the stock career and a build with no rules never call the native side", async () => {
    const t = load([]);
    await t.career.applyLooks(t.career.find("s/2008"));
    await t.career.restoreLooks();
    assert.strictEqual(t.calls.length, 0);
});

test("a fresh view puts the rules back once for a stock career", async () => {
    const t = load(RULES);
    await t.career.applyLooks(t.career.find("stock"));
    await t.career.restoreLooks();
    assert.deepStrictEqual(t.calls.map((c) => c.method), ["restore"]);
});

test("a career whose type the launcher does not tell neither sets nor restores the rules", async () => {
    const t = load(RULES, { status: 500, json: null });
    await t.career.prepareLoad("save1");
    assert.strictEqual(t.calls.length, 0);
});
