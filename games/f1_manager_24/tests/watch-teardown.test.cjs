"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

test("skip DataStore watches cancelled earlier in the same poll", () => {
    const api = {};
    const file = path.join(__dirname, "../core/lib/data.js");
    new Function("define", fs.readFileSync(file, "utf8"))(
        (_, factory) => factory(null, api, {})
    );

    let value = 0;
    api.attach({ getValue: () => value });
    const calls = [];
    const options = { immediate: false, poll: true };
    api.watch("RaceSim", "lap", () => second.remove(), options);
    const second = api.watch("RaceSim", "lap", n => calls.push(n), options);
    api.watch("RaceSim", "lap", n => calls.push(n * 10), options);
    value = 1;
    api.poll();
    assert.deepEqual(calls, [10]);
});
