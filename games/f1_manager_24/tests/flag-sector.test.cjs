"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

test("report sector changes during a continuing yellow flag", () => {
    const api = {};
    const file = path.join(__dirname, "../core/std/race.js");
    new Function("define", fs.readFileSync(file, "utf8"))(
        (_, factory) => factory(null, api, { get: (context, key) => context[key] })
    );

    const seen = [];
    const emit = (_, event) => seen.push(event.sector);
    for (const sector of [1, 1, 2, 2])
        api.flagFrom({ type: 89, sector }, emit);
    assert.deepEqual(seen, [1, 2]);
    assert.equal(api.view.session.flag.sector, 2);
});
