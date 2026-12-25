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

test("a team has its record's colour, also when the record came after the team was first read", () => {
    const api = {};
    const file = path.join(__dirname, "../core/std/race.js");
    new Function("define", fs.readFileSync(file, "utf8"))(
        (_, factory) => factory(null, api, { getMany: () => ({ teamName: "McLaren", driver1ID: 5, driver2ID: 7 }) })
    );

    const own = new Map();
    api.setTeamColour((id) => own.get(id) || null);
    assert.equal(api.view.team(2).colourHex, "#FF8000");
    own.set(2, "#B4BBC2");
    assert.equal(api.view.team(2).colourHex, "#B4BBC2");
    assert.equal(api.view.team(2), api.view.team(2));
    assert.equal(api.view.team(1).colourHex, "#E8002D");
});
