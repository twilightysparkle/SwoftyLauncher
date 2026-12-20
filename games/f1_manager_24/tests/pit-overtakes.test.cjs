"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

test("exclude pit exits and retired cars from on-track overtakes", () => {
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

    const a = { carID: 1, racePosition: 1, inPits: true };
    const b = { carID: 2, racePosition: 2 };
    rows.RaceStandings.push(a, b);
    api.setStageNames({ EWeekendStage: { 1: "Race" } });
    const events = [];
    const poll = () => api.poll((name) => events.push(name));
    poll();
    a.inPits = false;
    const swap = () => {
        [a.racePosition, b.racePosition] = [b.racePosition, a.racePosition];
        poll();
    };
    swap();
    assert.ok(events.includes("pit:out"));
    assert.ok(!events.includes("overtake"));
    swap();
    b.raceCompleteState = 3;
    swap();
    assert.equal(events.filter(name => name === "overtake").length, 1);
});
