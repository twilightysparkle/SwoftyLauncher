"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

test("avoid resetting tyre age on incomplete standings updates", () => {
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

    const car = { carID: 4, lapCount: 6, pitStopHadNum: 0, tyresType: 2 };
    rows.RaceStandings.push(car);
    api.setStageNames({ EWeekendStage: { 1: "Race" } });
    const events = [];
    const poll = () => api.poll((name) => events.push(name));
    poll();
    delete car.tyresType;
    delete car.pitStopHadNum;
    poll();
    assert.equal(api.view.car(4).tyreAge, 6);
    car.tyresType = 2;
    car.lapCount++;
    poll();
    assert.equal(api.view.car(4).tyreAge, 7);
    car.pitStopHadNum = 1;
    poll();
    assert.equal(api.view.car(4).tyreAge, 0);
});
