"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

test("log rejected addon event handlers under their owner", async () => {
    const calls = [];
    const log = { scoped: owner => ({ error: (...args) => calls.push([owner, ...args]) }) };
    const api = {};
    const file = path.join(__dirname, "../core/lib/events.js");
    new Function("define", fs.readFileSync(file, "utf8"))(
        (_, factory) => factory(null, api, log)
    );

    const bus = new api.Bus();
    const error = new Error("async failure");
    const rejected = Promise.reject(error);
    rejected.catch(() => {}); // Keep the failing baseline isolated from the test runner.
    bus.on("tick", () => rejected, "timing");
    bus.on("tick", () => calls.push("ok"));
    bus.emit("tick");
    await Promise.resolve();
    assert.deepEqual(calls, ["ok", ["timing", "listener for tick failed", error]]);
});
