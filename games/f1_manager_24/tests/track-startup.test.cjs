"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

test("retry track metadata when the weekend starts before TrackData arrives", () => {
    let track = {};
    let reads = 0;
    const data = {
        get: (_, key, fallback) => key === "currentStage" ? 1 : fallback,
        getMany: path => path[1] === "TrackData" ? (reads++, track) : {},
        children: () => [],
    };
    const api = {};
    const file = path.join(__dirname, "../core/std/race.js");
    new Function("define", fs.readFileSync(file, "utf8"))(
        (_, factory) => factory(null, api, data)
    );

    api.setStageNames({ EWeekendStage: { 1: "Race" } });
    const events = [];
    const poll = () => api.poll((name) => events.push(name));
    poll();
    assert.equal(api.view.session.trackId, null);
    track = { trackID: 0, name: "Test circuit" };
    poll();
    poll();
    assert.equal(api.view.session.trackName, "Test circuit");
    assert.equal(reads, 2);
    assert.equal(events.filter(name => name === "weekend:start").length, 1);
});
