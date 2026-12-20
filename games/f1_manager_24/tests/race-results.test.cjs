"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

test("retain final results after the post-race store unloads", () => {
    let stage = 1;
    const rows = { RaceStandings: [], PostRace: [] };
    const data = {
        get: (_, key, fallback) => key === "currentStage" ? stage : fallback,
        getMany: path => (rows[path[1]] || [])[path.at(-1)] || {},
        children: path => Object.keys(rows[path[1]] || []),
    };
    const api = {};
    const file = path.join(__dirname, "../core/std/race.js");
    new Function("define", fs.readFileSync(file, "utf8"))(
        (_, factory) => factory(null, api, data)
    );

    rows.RaceStandings.push({ carID: 3, driverID: 7 });
    api.setStageNames({ EWeekendStage: { 1: "Race" } });
    const events = [];
    const poll = () => api.poll((name) => events.push(name));
    poll();
    stage = 2;
    rows.PostRace.push({ driverID: 7, pointGain: 10, totalRaceTime: 3500 });
    poll();
    assert.equal(api.view.car(3).points, 10);
    rows.PostRace[0].pointGain = 0;
    poll();
    rows.PostRace = [];
    poll();
    assert.equal(api.view.car(3).points, 0);
    assert.equal(api.view.car(3).raceTime, 3500);
});
