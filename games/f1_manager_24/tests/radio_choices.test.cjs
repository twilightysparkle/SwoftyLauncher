"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

test("a radio overlay hides ordinary comms but leaves pit choices on the driver panel", async () => {
    const elements = {};
    function TeamCommSkin() {}
    const game = { loadAll: async ([name]) => ({ [name]: { TeamCommSkin } }) };
    const define = (deps, factory) => factory(null, elements, {}, game);
    new Function("define", fs.readFileSync(path.join(__dirname, "..", "core", "std", "elements.js"), "utf8"))(define);
    const h = (type, props, child) => ({ type, props, child });
    const p = { h, createElement: h };
    elements.install(p);
    await elements.prepare("RaceWeekend", ["race.team_radio"]);
    const overlay = elements.hide("race.team_radio", "test", true);
    assert.equal(p.h(TeamCommSkin, { modifiers: "driver1" }, false), null);
    const buttons = { choices: ["pit", "ignore"] };
    for (const modifiers of ["driver1 paused", "paused driver2", "paused"]) {
        const prompt = p.createElement(TeamCommSkin, { modifiers }, buttons);
        assert.equal(prompt.type, TeamCommSkin);
        assert.equal(prompt.child, buttons);
    }
    overlay.remove();
    assert.equal(p.h(TeamCommSkin, {}).type, TeamCommSkin);
});
