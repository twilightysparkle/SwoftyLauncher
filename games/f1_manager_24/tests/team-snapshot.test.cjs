"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

test("protect cached driver lists from mutation by another addon", () => {
    const api = {};
    const file = path.join(__dirname, "../core/std/race.js");
    new Function("define", fs.readFileSync(file, "utf8"))(
        (_, factory) => factory(null, api, { getMany: () => ({ teamName: "Team", driver1ID: 5, driver2ID: 7 }) })
    );

    const team = api.view.team(1);
    assert.throws(() => team.driverIds.pop(), TypeError);
    assert.deepEqual(api.view.team(1).driverIds, [5, 7]);
});
