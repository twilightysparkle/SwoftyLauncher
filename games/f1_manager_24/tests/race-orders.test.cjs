"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

function native() {
    const api = {};
    let watcher = null;
    const log = { error() { }, warn() { }, info() { } };
    const file = path.join(__dirname, "../core/std/native.js");
    new Function("define", "setTimeout", "clearTimeout", fs.readFileSync(file, "utf8"))(
        (_, factory) => factory(null, api, { hello: () => Promise.resolve(null), connect: () => new Promise(() => { }) }, { scoped: () => log, core: log },
            { watch(fn) { watcher = fn; return { remove() { } }; }, hooked: () => true }),
        () => 0, () => { }
    );
    const got = [];
    api.hookOrders();
    api.forAddon("test", ["race.control"]).on("race.local_command", (o) => got.push({ car: o.car, command: o.command, args: o.args }));
    return { got, press: (...args) => { watcher(args); return got.pop(); } };
}

test("a pit call keeps its reason, and taking one back is a cancel", () => {
    const { press } = native();
    assert.deepEqual(press("PitStopCallInCar", 3, 7), { car: 3, command: "pit_call_in", args: { value: true, reason: 7 } });
    assert.equal(press("PitStopCancelCallInCar", 3).command, "pit_cancel");
    assert.deepEqual(press("CancelPitStopRequest", 3), { car: 3, command: "pit_cancel", args: { value: true } });
});

test("every change of a race plan is reported for its car", () => {
    const { press } = native();
    assert.deepEqual(press("StrategySetActiveStrategy", 2, 1), { car: 2, command: "strategy", args: { value: 1 } });
    assert.deepEqual(press("StrategyUpdateStrategy", 2), { car: 2, command: "strategy_update", args: { value: true } });
    assert.deepEqual(press("StrategyDeleteStrategy", 2, 4), { car: 2, command: "strategy_delete", args: { value: 4 } });
});

test("everything the set-up screen changes is reported for its car", () => {
    const { press } = native();
    assert.equal(press("SetPreviewCarSetup", 2, { toe: 0.5 }).command, "setup_preview");
    for (const name of ["QualifyingSetFlyingLapCount", "QualifyingSetIncludeCooldownLaps", "QualifyingSetAdditionalLapsOfFuel"])
        assert.deepEqual(press(name, 3, 2), { car: 3, command: "run_plan", args: { value: 2 } });
    assert.deepEqual(press("RevertToBestSetup", 2), { car: 2, command: "setup_best", args: {} });
    assert.deepEqual(press("CancelActiveSessionSetup", 2), { car: 2, command: "setup_cancel", args: {} });
    assert.deepEqual(press("StopAutomaticMode", 2), { car: 2, command: "auto_stop", args: {} });
});

test("the driver a player picks is reported with its seat, as the game doesn't say the car", () => {
    const { press } = native();
    assert.deepEqual(press("CarDriverLoadoutUpdated", 2, "142"), { car: null, command: "car_driver", args: { seat: 2, driver: 142 } });
});
