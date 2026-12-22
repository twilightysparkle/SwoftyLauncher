import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const source = fs.readFileSync(path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer/mp/tell.js"), "utf8");

// A guest with cars 3 and 4 in the first laps of a race. Both plan a stop on lap 20.
async function world({ host = false, toast = true, view = "RaceWeekend", kind = "race", state = "active" } = {}) {
    let now = 1000000;
    let module = null;
    class FakeDate extends Date { static now() { return now; } }
    vm.runInNewContext(source, { define: (_d, f) => { module = f(); }, Date: FakeDate, Promise });
    const shown = [];
    const polls = new Set();
    const topics = new Set();
    const warnings = [];
    const values = {
        "RaceSim/PlayerCar1/index": 3, "RaceSim/PlayerCar2/index": 4,
        "RaceSim/PlayerCar1/CarInteraction/pitStopState": 0, "RaceSim/PlayerCar2/CarInteraction/pitStopState": 0,
    };
    for (const car of [3, 4])
        Object.assign(values, { [`RaceSim/CarStrategies/${car}/currentSelectedStrategy`]: 1, [`RaceSim/CarStrategies/${car}/1/Current/currentStint`]: 0,
            [`RaceSim/CarStrategies/${car}/1/Current/stintCount`]: 2, [`RaceSim/CarStrategies/${car}/1/Current/Stints/0/pitLap`]: 20 });
    const car = (carId, staffId, lastName, isPlayer) => ({ carId, isPlayer, lap: 1, finished: false, inPit: false, driver: { staffId, lastName } });
    const race = { session: { stage: 10, kind, state, inSession: true }, cars: [car(3, 71, "Moss", true), car(4, 72, "Clark", true), car(9, 73, "Hill", false)] };
    const live = { me: "a", members: [{ id: "a", host }, { id: "b", host: !host }], race: { session: "Race" } };
    const service = { show: (title, _s, _i, _a, d) => shown.push(title + " | " + d.description) };
    const std = {
        screen: { view }, race, log: { warn: (m) => warnings.push(m) },
        events: { on: (_n, f) => { polls.add(f); return { remove: () => polls.delete(f) }; } },
        game: { data: { get: (p, name, other) => values[p.concat(name).join("/")] ?? other }, require: () => (toast ? Promise.resolve(service) : Promise.reject(new Error("not there"))) },
    };
    const undo = module.mount(std, { get: () => ({ live }), on: (_n, f) => { topics.add(f); return () => topics.delete(f); } });
    await new Promise(setImmediate);
    const w = {
        shown, race, live, values, module, undo, polls, topics, warnings, service,
        run(ms) { for (let t = 0; t < ms; t += 250) { now += 250; [...polls].forEach((f) => f()); } },
        decide(body, info) { [...topics].forEach((f) => f({ topic: "racecontrol.decision", body }, info)); },
        lap(n) { race.cars.forEach((c) => { c.lap = n; }); },
    };
    return w;
}

const START = "Order your pit stops | Your cars don't make their planned stops by themselves.";

test("a guest hears once that stops need an order, but not over the start", async () => {
    const w = await world({ state: "waiting-for-lights" });
    w.run(60000);
    assert.deepEqual(w.shown, []);
    w.race.session.state = "active";
    w.run(9000);
    assert.deepEqual(w.shown, []);
    w.run(60000);
    assert.deepEqual(w.shown, [START]);
});

test("the host, a spectator's room and other sessions hear nothing of stops", async () => {
    for (const how of [{ host: true }, { kind: "qualifying" }, { view: "TeamManagement" }]) {
        const w = await world(how);
        w.lap(20);
        w.run(60000);
        assert.deepEqual(w.shown, []);
    }
});

test("on the lap of a planned stop each car without an order is named once, one toast after the other", async () => {
    const w = await world();
    w.run(30000);
    w.shown.length = 0;
    w.lap(19);
    w.run(20000);
    assert.deepEqual(w.shown, []);
    w.lap(20);
    w.run(1000);
    assert.deepEqual(w.shown, ["Moss is due to stop | No stop is ordered yet. Order it now."]);
    w.run(60000);
    assert.deepEqual(w.shown.length, 2);
    assert.match(w.shown[1], /^Clark/);
});

test("a stop that is ordered, or gets ordered while its toast waits, is not told", async () => {
    const w = await world();
    w.run(30000);
    w.shown.length = 0;
    w.values["RaceSim/PlayerCar1/CarInteraction/pitStopState"] = 1;
    w.lap(20);
    w.run(20000);
    assert.equal(w.shown.length, 1);
    assert.match(w.shown[0], /^Clark/);
    const late = await world();
    late.run(30000);
    late.shown.length = 0;
    late.lap(20);
    late.run(1000);
    late.values["RaceSim/PlayerCar2/CarInteraction/pitStopState"] = 1;
    late.run(20000);
    assert.equal(late.shown.length, 1);
    assert.match(late.shown[0], /^Moss/);
});

test("no planned stop left, or a plan that can't be read: no word", async () => {
    const w = await world();
    w.run(30000);
    w.shown.length = 0;
    w.values["RaceSim/CarStrategies/3/1/Current/currentStint"] = 1;
    delete w.values["RaceSim/PlayerCar2/CarInteraction/pitStopState"];
    w.lap(40);
    w.run(20000);
    assert.deepEqual(w.shown, []);
});

test("decisions about the player's own cars are told, others and old ones are not", async () => {
    const w = await world({ host: true });
    w.run(11000);
    w.decide({ car: 9, driver: 73, decision: "time_penalty", seconds: 5 });
    w.decide({ car: 3, driver: 71, decision: "time_penalty", seconds: 10 }, { old: true });
    w.run(1000);
    assert.deepEqual(w.shown, []);
    w.decide({ car: 3, driver: 71, decision: "time_penalty", seconds: 5 });
    w.decide({ car: 4, decision: "position_drop", grid_places: 3 });
    w.run(1000);
    assert.deepEqual(w.shown, ["Stewards' decision | Moss: 5 second penalty"]);
    w.run(8000);
    assert.equal(w.shown[1], "Stewards' decision | Clark: grid drop, 3 places");
});

test("other screens share the queue, and one that is no longer true is dropped", async () => {
    const w = await world({ host: true });
    w.run(11000);
    const args = (title) => [title, 0, "", undefined, { description: "x" }, {}];
    let wanted = true;
    assert.equal(w.module.say(args("one")), true);
    w.module.say(args("two"), () => wanted);
    w.module.say(args("three"));
    wanted = false;
    w.run(8000);
    assert.deepEqual(w.shown, ["one | x", "three | x"]);
    w.undo();
    assert.equal(w.module.say(args("four")), false);
    assert.deepEqual([w.polls.size, w.topics.size], [0, 0]);
});

test("without the game's toast, or when it fails, nothing happens", async () => {
    const w = await world({ toast: false });
    w.lap(20);
    w.run(60000);
    w.decide({ car: 3, decision: "warning" });
    assert.deepEqual([w.shown, w.warnings], [[], []]);
    const bad = await world();
    bad.service.show = () => { throw new Error("boom"); };
    bad.run(60000);
    assert.equal(bad.warnings.length, 1);
});
