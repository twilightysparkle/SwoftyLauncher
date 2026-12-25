import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";

const mp = path.join(path.dirname(fileURLToPath(import.meta.url)), "../ui/swofty/addons/swofty.f1m-multiplayer/mp");
const plain = (x) => JSON.parse(JSON.stringify(x));
const PARTS = { toe: 0.1, camber: 0.2, antiRollBarsStiffness: 0.3, frontWingAngle: 0.4, rearWingAngle: 0.5 };
const SET_UP = { car: 4, command: "car_setup", args: { toe: 0.1, camber: 0.2, anti_roll: 0.3, front_wing: 0.4, rear_wing: 0.5, fuel: 9, tyre: 1, tyre_type: 1 } };

function values() {
    const all = { "Weekend.currentStage": 6 };
    for (const n of [1, 2]) {
        const car = n + 3;
        Object.assign(all, { [`RaceSim.PlayerCar${n}.index`]: car, [`RaceSim.PlayerCar${n}.driverIndex`]: n + 5, [`Weekend.TyreSets.${car}.activeTyreSet`]: 1,
            [`Weekend.TyreSets.${car}.0.wear`]: 0.3, [`Weekend.TyreSets.${car}.1.wear`]: 0 });
        for (const [k, v] of Object.entries(PARTS))
            all[`RaceSim.PlayerCar${n}.CarSetup.CurrentCarSetup.${k}`] = v;
    }
    return all;
}

// A set-up page after a load. `press`: what the game does with its own start: "keeps", or "asks" the player something.
function world(press = "keeps") {
    const w = { time: 1000, timers: [], pressed: 0, heard: [], refused: [], complete: true, asks: false, data: values() };
    const globals = {
        Date: { now: () => w.time },
        setTimeout: (fn, ms) => { const t = { fn, at: w.time + ms }; w.timers.push(t); return t; },
        clearTimeout: (t) => { w.timers = w.timers.filter((x) => x !== t); },
    };
    w.pass = (ms) => {
        const end = w.time + ms;
        for (let t; (t = w.timers.filter((x) => x.at <= end).sort((a, b) => a.at - b.at)[0]);) {
            w.time = t.at;
            w.timers = w.timers.filter((x) => x !== t);
            t.fn();
        }
        w.time = end;
    };
    const Native = { create: () => ({ wrap: (_id, _name, o) => { w.wrap = o; }, watchScreen: (fn) => { w.goes = (name) => fn({ name }); }, remove: () => { w.removed = true; } }) };
    const Options = { model: { asks: () => w.asks, complete: () => w.complete } };
    let made = null;
    vm.runInNewContext(fs.readFileSync(path.join(mp, "again.js"), "utf8"), { ...globals, define: (_d, f) => { made = f(Native, Options); } });
    w.model = made.model;
    w.read = { get: (c, k, or) => ([...c, k].join(".") in w.data ? w.data[[...c, k].join(".")] : or) };
    w.gate = { held: true, kept: false, needs: () => [] };
    // The gate keeps a press and says so at once.
    w.press = () => { if (!w.gate.kept) { w.gate.kept = true; w.heard.push(plain(w.part.seen())); } };
    w.page = { state: {}, onAdvanceNext: () => { w.pressed += 1; if (press === "keeps") w.press(); } };
    const act = { again: (part) => { w.part = part; return () => { w.part = null; }; }, notAgain: (a) => { w.refused.push(plain(a).why); } };
    w.stop = made.mount({ screen: { view: "RaceWeekend" }, game: { data: w.read }, gate: w.gate }, null, act);
    w.opens = () => { w.goes("PreSession"); w.wrap.when({}, w.page); };
    w.cars = () => plain(w.model.cars(w.read));
    w.ask = (more) => w.part.ask({ session_type: 6, cars: w.was, set: [], ...more });
    w.was = w.cars();
    return w;
}

test("the start is pressed once more on the loaded page, once, and says that it is the page's own", () => {
    const w = world();
    w.ask();
    w.pass(2000);
    assert.equal(w.pressed, 0, "the page is not there yet");
    w.opens();
    w.ask();
    w.pass(3000);
    assert.equal(w.pressed, 1);
    assert.deepEqual(w.heard, [{ cars: w.was, again: true }]);
    w.ask();
    w.pass(30000);
    assert.equal(w.pressed, 1, "never twice");
    assert.deepEqual(w.refused, []);
    w.gate.kept = false;
    w.press();
    assert.equal(w.heard[1].again, undefined, "the player's own press is not the page's");
    assert.equal(w.timers.length, 0);
});

test("another car, driver, set-up, tyre set, wear or session is never pressed", () => {
    const changes = [["RaceSim.PlayerCar2.index", 9, "cars"], ["RaceSim.PlayerCar1.driverIndex", 9, "cars"], ["Weekend.TyreSets.4.activeTyreSet", 0, "cars"],
        ["Weekend.TyreSets.5.1.wear", 0.2, "cars"], ["Weekend.currentStage", 7, "session"], ["RaceSim.PlayerCar1.CarSetup.CurrentCarSetup.toe", undefined, "unread"]];
    for (const part of Object.keys(PARTS))
        changes.push([`RaceSim.PlayerCar2.CarSetup.CurrentCarSetup.${part}`, 0.9, "cars"]);
    for (const [key, value, why] of changes) {
        const w = world();
        w.data[key] = value;
        if (key.endsWith("index")) // The other car has a set-up and tyres of its own.
            Object.assign(w.data, { "Weekend.TyreSets.9.activeTyreSet": 1, "Weekend.TyreSets.9.1.wear": 0 });
        w.opens();
        w.ask();
        w.pass(30000);
        assert.deepEqual([w.pressed, w.refused], [0, [why]], key);
        assert.equal(w.timers.length, 0, key);
    }
});

test("what the player confirmed before the load may differ from the page, not from what was shown", () => {
    const other = (w) => {
        w.data["RaceSim.PlayerCar1.CarSetup.CurrentCarSetup.toe"] = 0.9;
        w.data["Weekend.TyreSets.4.activeTyreSet"] = 0;
    };
    const w = world();
    other(w);
    w.opens();
    w.ask({ set: [SET_UP] });
    w.pass(3000);
    assert.equal(w.pressed, 1, "the order gives the car both");
    const later = world();
    other(later);
    later.opens();
    later.ask({ set: [{ car: 4, command: "tyre_select", args: { value: 0 } }, SET_UP] });
    later.pass(3000);
    assert.equal(later.pressed, 1, "the later order says which tyres");
    const orders = [[{ ...SET_UP, args: { ...SET_UP.args, toe: 0.7 } }], [{ ...SET_UP, args: { ...SET_UP.args, tyre: 0 } }], [{ ...SET_UP, args: { ...SET_UP.args, start_tyre: false } }],
        [SET_UP, { car: 4, command: "tyre_select", args: { value: 0 } }], [{ ...SET_UP, car: 11 }], [{ car: 4, command: "tyre_select", args: { value: 1 } }]];
    for (const set of orders) {
        const x = world();
        other(x);
        x.opens();
        x.ask({ set });
        x.pass(30000);
        assert.equal(x.pressed, 0, JSON.stringify(set));
        assert.equal(x.refused.length, 1, JSON.stringify(set));
    }
});

test("the page's data has to say the same for a while before the press", () => {
    const w = world();
    w.opens();
    w.ask();
    w.pass(500);
    w.data["RaceSim.PlayerCar1.CarSetup.CurrentCarSetup.toe"] = 0.9;
    w.pass(30000);
    assert.deepEqual([w.pressed, w.refused], [0, ["cars"]]);
});

test("a drop ends it: nothing is pressed after the ready was taken back", () => {
    const w = world();
    w.opens();
    w.ask();
    w.pass(900);
    w.part.drop();
    w.pass(30000);
    assert.deepEqual([w.pressed, w.refused, w.timers.length], [0, [], 0]);
});

test("the player's own press or a way back into the set-up goes before it", () => {
    const w = world();
    w.opens();
    w.ask();
    w.press();
    w.pass(30000);
    assert.deepEqual([w.pressed, w.refused, w.heard.length], [0, [], 1]);
    const back = world();
    back.opens();
    back.ask();
    back.goes("CarSetup");
    back.pass(30000);
    assert.deepEqual([back.pressed, back.refused], [0, ["left"]]);
});

test("a question of the game, a missing part or a gate that holds nothing keeps it from pressing", () => {
    const breaks = [(w) => { w.asks = true; }, (w) => { w.complete = false; }, (w) => { w.gate.held = false; }, (w) => { w.gate.needs = () => [{ car: 4 }]; }, (w) => { w.page.state.disableContinueButton = true; }];
    for (const spoil of breaks) {
        const w = world();
        spoil(w);
        w.opens();
        w.ask();
        w.pass(30000);
        assert.deepEqual([w.pressed, w.refused], [0, ["unread"]], String(spoil));
    }
});

test("a press that opens a question instead is given back to the player", () => {
    const w = world("asks");
    w.opens();
    w.ask();
    w.pass(30000);
    assert.deepEqual([w.pressed, w.refused], [1, ["unread"]]);
    w.press();
    assert.equal(w.heard[0].again, undefined, "a later yes is the player's own");
});

test("the screen taken out leaves no timer and no page behind", () => {
    const w = world();
    w.opens();
    w.ask();
    w.stop();
    w.pass(30000);
    assert.deepEqual([w.pressed, w.refused, w.timers.length, w.part, w.removed], [0, [], 0, null, true]);
});
