"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

test("reject invalid race camera targets and propagate send failures", () => {
    const api = {};
    const file = path.join(__dirname, "../core/std/race.js");
    new Function("define", fs.readFileSync(file, "utf8"))(
        (_, factory) => factory(null, api, {})
    );

    const calls = [];
    api.setSender((name, id) => { calls.push([name, id]); });
    for (const id of [NaN, Infinity, -1, 1.2])
        assert.equal(api.view.follow(id), false);
    assert.equal(api.view.follow(0), true);
    assert.deepEqual(calls, [["SetCameraTarget", 0]]);
    api.setSender(() => false);
    assert.equal(api.view.follow(1), false);
});
