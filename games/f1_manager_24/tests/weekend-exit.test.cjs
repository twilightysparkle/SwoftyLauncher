"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

test("clear live race telemetry when leaving a weekend", () => {
    let stage = 1;
    const data = {
        get: (_, key, fallback) => key === "currentStage" ? stage : fallback,
        getMany: () => ({ currentLap: 8, trackID: 9, safetyCarActive: true }),
        children: () => [],
    };
    const api = {};
    const file = path.join(__dirname, "../core/std/race.js");
    new Function("define", fs.readFileSync(file, "utf8"))(
        (_, factory) => factory(null, api, data)
    );

    const initial = api.view.session;
    api.setStageNames({ EWeekendStage: { 1: "Race" } });
    const events = [];
    const poll = () => api.poll((name) => events.push(name));
    poll();
    assert.equal(api.view.session.lap, 8);
    stage = null;
    poll();
    assert.ok(events.includes("weekend:end"));
    assert.deepEqual(api.view.session, initial);
});
