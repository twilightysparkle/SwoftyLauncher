"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

test("skip listeners removed during event dispatch", () => {
    const api = {};
    const file = path.join(__dirname, "../core/lib/events.js");
    new Function("define", fs.readFileSync(file, "utf8"))(
        (_, factory) => factory(null, api, {})
    );

    const bus = new api.Bus();
    const calls = [];
    bus.on("tick", () => {
        bus.removeOwner("disabled");
        bus.on("tick", () => calls.push("new"));
    });
    bus.on("tick", () => calls.push("disabled"), "disabled");
    bus.on("tick", () => calls.push("live"));
    bus.emit("tick");
    assert.deepEqual(calls, ["live"]);
});
