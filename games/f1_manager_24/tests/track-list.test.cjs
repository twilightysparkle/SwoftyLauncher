"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

const CORE = path.join(__dirname, "..", "core");

function define(file, lookup) {
    let deps = null;
    let factory = null;
    new Function("define", "setTimeout", "clearTimeout", fs.readFileSync(path.join(CORE, file), "utf8"))(
        (d, f) => { deps = d; factory = f; }, () => 0, () => { });
    const exports = {};
    factory.apply(null, deps.map((d) => (d === "exports" ? exports : d === "require" ? () => ({}) : lookup[d])));
    return exports;
}

test("std.tracks lists what the hello says of each added track", () => {
    const log = { core: { warn() { } } };
    const tracks = define("std/tracks.js", { "../lib/log": log });
    const wrappers = define("std/wrappers.js", { "./tracks": tracks, "./gate": {} });
    tracks.setSlots("ok", [
        { id: 45, name: "Swofty45", title: "Mugello", key: "you.pack/mugello", addon: "you.pack", version: "1.0.0", hash: "ab" },
        { id: 30, name: "Jerez" },
    ]);
    const view = wrappers.tracks();
    assert.deepEqual(view.added, [45, 30]);
    assert.deepEqual(view.list, [
        { id: 45, name: "Mugello", key: "you.pack/mugello", addon: "you.pack", version: "1.0.0", hash: "ab" },
        { id: 30, name: "Jerez" },
    ]);
    tracks.setSlots("unavailable: not armed", [{ id: 45 }]);
    assert.deepEqual(view.list, []);
});
