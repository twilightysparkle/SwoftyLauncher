"use strict";
const test = require("node:test");
const assert = require("node:assert");
const fs = require("node:fs");
const path = require("node:path");

function load(file) {
    let module = null;
    const define = (deps, factory) => { module = {}; factory(null, module); };
    new Function("define", fs.readFileSync(path.join(__dirname, "..", "core", file), "utf8"))(define);
    return module;
}

const stop = load("lib/stop.js");
const tracks = load("std/tracks.js");

function available() {
    return (id) => tracks.available(id);
}

test("a weekend advance to an own id the game does not have is blocked", () => {
    tracks.setSlots("unavailable: not armed", []);
    for (const advance of [5, 17, 22, 39, 40, 41, 42])
        assert.strictEqual(stop.blocks(advance, { race: 127, id: 29 }, available()), true, "advance " + advance);
});

test("a stock id passes, free slot 28 included", () => {
    tracks.setSlots("unavailable: not armed", []);
    for (const id of [1, 8, 16, 26, 28])
        assert.strictEqual(stop.blocks(42, { race: 1, id }, available()), false, "id " + id);
});

test("an own id the game loaded passes", () => {
    tracks.setSlots("ok", [{ id: 29 }, { id: 36 }]);
    assert.strictEqual(stop.blocks(42, { race: 1, id: 29 }, available()), false);
    assert.strictEqual(stop.blocks(42, { race: 1, id: 36 }, available()), false);
    assert.strictEqual(stop.blocks(42, { race: 1, id: 37 }, available()), true);
});

test("an advance that is not into a weekend never blocks", () => {
    tracks.setSlots("unavailable: not armed", []);
    for (const advance of [0, 3, 6, 12, 15, null])
        assert.strictEqual(stop.blocks(advance, { race: 1, id: 29 }, available()), false, "advance " + advance);
});

test("no next race passes", () => {
    assert.strictEqual(stop.blocks(42, null, available()), false);
});
