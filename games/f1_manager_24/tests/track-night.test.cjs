"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

const BAHRAIN = 2;
const SUZUKA = 17;
const OWN = 29;

function load() {
    const api = {};
    const file = path.join(__dirname, "../core/std/tracks.js");
    new Function("define", fs.readFileSync(file, "utf8"))(
        (_, factory) => factory(null, api, { core: { warn() {} } })
    );
    api.setSlots("ok", [{ id: OWN }]);
    const asked = [];
    const StageManager = {
        isNightTimeSession(id, overview) {
            asked.push([id, overview]);
            return id === BAHRAIN;
        },
    };
    assert.equal(api.installStageManager({ StageManager }), true);
    return { api, asked, night: (id) => StageManager.isNightTimeSession(id, true) };
}

test("a track that runs by day shows the sun on a base raced at night", () => {
    const { api, asked, night } = load();
    api.setBase(OWN, BAHRAIN, "a", "day");
    assert.equal(night(OWN), false);
    assert.deepEqual(asked, []);
    assert.equal(night(BAHRAIN), true, "the stock track keeps its moon");
});

test("a track without time_of_day follows its base", () => {
    const { api, asked, night } = load();
    api.setBase(OWN, BAHRAIN, "a");
    assert.equal(night(OWN), true);
    assert.deepEqual(asked, [[BAHRAIN, true]]);
    api.setBase(OWN, SUZUKA, "a");
    assert.equal(night(OWN), false);
});

test("a track that runs at night shows the moon on a base raced by day", () => {
    const { api, asked, night } = load();
    api.setBase(OWN, SUZUKA, "a", "night");
    assert.equal(night(OWN), true);
    api.setBase(OWN, 25, "a", "night");
    night(OWN);
    assert.deepEqual(asked, [[BAHRAIN, true], [25, true]], "a base raced at night keeps its own sessions");
});

test("the country name still comes from the base", () => {
    const { api } = load();
    const util = { getTrackName: (id) => "TRACK_COUNTRY_" + id };
    api.installTrackUtil(util);
    api.setBase(OWN, BAHRAIN, "a", "day");
    assert.equal(util.getTrackName(OWN), "TRACK_COUNTRY_" + BAHRAIN);
});
