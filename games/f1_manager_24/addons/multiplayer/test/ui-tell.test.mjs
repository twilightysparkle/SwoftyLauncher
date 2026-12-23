import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { placeIn } from "./place-module.mjs";
import { fileURLToPath } from "node:url";
import { Note } from "./note-module.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const source = fs.readFileSync(path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer/mp/tell.js"), "utf8");

// A guest with cars 3 and 4 in the first laps of a race. Both plan a stop on lap 20.
async function world({ host = false, toast = true, view = "RaceWeekend", kind = "race", state = "active", lap = 1, page = [] } = {}) {
    let now = 1000000;
    let module = null;
    class FakeDate extends Date { static now() { return now; } }
    vm.runInNewContext(source, { define: (_d, f) => { module = f(placeIn({ document: { querySelector: (what) => what.split(", ").find((one) => page.includes(one)) || null } }), Note); }, Date: FakeDate, Promise });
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
    const car = (carId, staffId, lastName, isPlayer) => ({ carId, isPlayer, lap: 1, finished: false, inPit: false, tyre: "medium", tyreWear: 10, driver: { staffId, lastName } });
    const plan = (n, ...laps) => {
        values[`RaceSim/CarStrategies/${n}/1/Current/stintCount`] = laps.length + 1;
        laps.forEach((l, i) => { values[`RaceSim/CarStrategies/${n}/1/Current/Stints/${i}/pitLap`] = l; });
    };
    const race = { session: { stage: 10, kind, state, inSession: true }, cars: [car(3, 71, "Moss", true), car(4, 72, "Clark", true), car(9, 73, "Hill", false)] };
    race.cars.forEach((c) => { c.lap = lap; });
    const live = { me: "a", members: [{ id: "a", host }, { id: "b", host: !host }], race: { session: "Race" } };
    const notices = [];
    const service = { show: (title, _s, _i, _a, d) => shown.push(title + " | " + d.description) };
    const std = {
        screen: { view }, race, log: { warn: (m) => warnings.push(m) },
        events: { on: (_n, f) => { polls.add(f); return { remove: () => polls.delete(f) }; } },
        game: { data: { get: (p, name, other) => values[p.concat(name).join("/")] ?? other }, require: () => (toast ? Promise.resolve(service) : Promise.reject(new Error("not there"))) },
    };
    const undo = module.mount(std, { get: () => ({ live, notices }), on: (_n, f) => { topics.add(f); return () => topics.delete(f); } });
    await new Promise(setImmediate);
    const w = {
        shown, race, live, notices, values, module, undo, polls, topics, warnings, service,
        run(ms) { for (let t = 0; t < ms; t += 250) { now += 250; [...polls].forEach((f) => f()); } },
        decide(body, info) { [...topics].forEach((f) => f({ topic: "racecontrol.decision", body }, info)); },
        lap(n) { race.cars.forEach((c) => { c.lap = n; }); },
        plan,
        pit(n, after) {
            const c = race.cars.find((o) => o.carId === n);
            c.inPit = true;
            this.run(1000);
            Object.assign(c, after, { inPit: false });
            this.run(1000);
        },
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
    w.lap(18);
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

test("each car is named a lap early too, and an early word that comes too late is dropped", async () => {
    const w = await world();
    w.run(30000);
    w.shown.length = 0;
    w.lap(19);
    w.run(60000);
    assert.deepEqual(w.shown, ["Moss is due to stop next lap | No stop is ordered yet. Order it now.",
        "Clark is due to stop next lap | No stop is ordered yet. Order it now."]);
    w.lap(20);
    w.run(60000);
    assert.deepEqual(w.shown.slice(2).map((s) => s.split(" | ")[0]), ["Moss is due to stop", "Clark is due to stop"]);
    const fast = await world();
    fast.run(30000);
    fast.shown.length = 0;
    fast.lap(19);
    fast.run(1000);
    fast.lap(20);
    fast.run(60000);
    assert.deepEqual(fast.shown.map((s) => s.split(" | ")[0]), ["Moss is due to stop next lap", "Moss is due to stop", "Clark is due to stop"]);
});

const only = (w, name) => w.shown.filter((s) => s.startsWith(name)).map((s) => s.split(" | ")[0]);

test("a stop made counts although the game's own count stands still, also an early one", async () => {
    const w = await world();
    w.plan(3, 20, 40);
    w.plan(4, 20, 40);
    w.run(30000);
    w.lap(15);
    w.pit(3, { tyreWear: 0 });
    w.pit(4, { tyre: "hard" });
    w.lap(20);
    w.run(60000);
    w.lap(38);
    w.run(60000);
    assert.deepEqual([only(w, "Moss"), only(w, "Clark")], [[], []]);
    w.lap(39);
    w.run(60000);
    assert.deepEqual([only(w, "Moss"), only(w, "Clark")], [["Moss is due to stop next lap"], ["Clark is due to stop next lap"]]);
    w.pit(3, { tyreWear: 0, tyre: "soft" });
    w.lap(60);
    w.run(60000);
    assert.deepEqual(only(w, "Moss"), ["Moss is due to stop next lap"]);
});

const order = (w, state) => { w.values["RaceSim/PlayerCar1/CarInteraction/pitStopState"] = state; };

test("a planned stop that was ordered is not told again when the stop itself goes unseen", async () => {
    for (const tyreWear of [10, null]) {
        const w = await world();
        w.race.cars[0].tyreWear = tyreWear;
        w.run(30000);
        w.lap(19);
        w.run(20000);
        assert.deepEqual(only(w, "Moss"), ["Moss is due to stop next lap"]);
        order(w, 1);
        w.run(1000);
        w.pit(3, {});
        order(w, 0);
        w.run(20000);
        w.lap(20);
        w.run(60000);
        w.lap(21);
        w.run(60000);
        assert.deepEqual(only(w, "Moss"), ["Moss is due to stop next lap"]);
    }
});

test("an order that outlasts its stop does not count for the next one", async () => {
    const w = await world();
    w.plan(3, 20, 40);
    w.run(30000);
    w.lap(18);
    order(w, 1);
    w.run(1000);
    w.pit(3, { tyreWear: 0 });
    w.run(2000);
    order(w, 0);
    w.lap(39);
    w.run(60000);
    w.lap(40);
    w.run(60000);
    assert.deepEqual(only(w, "Moss"), ["Moss is due to stop next lap", "Moss is due to stop"]);
});

test("a refused stop order brings the reminder back at once, however the refusal comes", async () => {
    const refusals = [
        (w) => w.notices.push({ id: 7, kind: "order_refused", text: "The host's game refused your pit_request order: car 3 is retiring" }),
        (w) => w.notices.push({ id: 7, kind: "order_refused", text: "The host's game refused your pit_request order: not now" }),
        (w) => { w.live.race.orders = [{ car: 3, command: "pit_request", pressed_at: 5, state: "refused", reason: "not now" }]; },
    ];
    for (const refuse of refusals)
        for (const [lap, says] of [[19, "Moss is due to stop next lap"], [20, "Moss is due to stop"]]) {
            const w = await world();
            w.run(30000);
            w.lap(18);
            w.run(1000);
            order(w, 1);
            w.lap(lap);
            w.run(20000);
            assert.deepEqual(only(w, "Moss"), []);
            refuse(w);
            w.run(4000);
            assert.deepEqual(only(w, "Moss"), []);
            order(w, 0);
            w.run(20000);
            assert.deepEqual(only(w, "Moss"), [says]);
        }
    const old = await world();
    old.run(30000);
    old.lap(17);
    order(old, 1);
    old.notices.push({ id: 7, kind: "order_refused", text: "The host's game refused your pit_cancel order: car 3 is in the pits" });
    old.run(1000);
    order(old, 0);
    old.run(20000);
    old.lap(19);
    old.run(20000);
    assert.deepEqual(only(old, "Moss"), []);
});

test("a withdrawn stop order brings the reminder back on the planned lap, not at once", async () => {
    const w = await world();
    w.run(30000);
    w.lap(18);
    order(w, 1);
    w.run(5000);
    order(w, 0);
    w.run(20000);
    w.lap(19);
    w.run(20000);
    assert.deepEqual(only(w, "Moss"), []);
    w.lap(20);
    w.run(60000);
    assert.deepEqual(only(w, "Moss"), ["Moss is due to stop"]);

    const on = await world();
    on.run(30000);
    on.lap(20);
    order(on, 1);
    on.run(5000);
    order(on, 0);
    on.run(60000);
    assert.deepEqual(only(on, "Moss"), []);
    on.lap(21);
    on.run(60000);
    assert.deepEqual(only(on, "Moss"), ["Moss is due to stop"]);
});

test("an order that goes just before the car shows in the pit lane was not withdrawn", async () => {
    const w = await world();
    w.run(30000);
    w.lap(20);
    order(w, 1);
    w.run(5000);
    order(w, 0);
    w.run(1000);
    w.pit(3, {});
    w.lap(21);
    w.run(60000);
    assert.deepEqual(only(w, "Moss"), []);
});

test("a drive through the pit lane is no stop", async () => {
    const w = await world();
    w.plan(3, 20, 40);
    w.run(30000);
    w.lap(10);
    w.pit(3, { tyreWear: 10.6 });
    w.lap(20);
    w.run(60000);
    assert.deepEqual(only(w, "Moss"), ["Moss is due to stop"]);
});

test("a player who comes into a running race hears nothing of stops planned for before that", async () => {
    const w = await world({ lap: 30 });
    w.plan(3, 20, 40);
    w.run(60000);
    assert.deepEqual([only(w, "Moss"), only(w, "Clark")], [[], []]);
    w.lap(40);
    w.run(60000);
    assert.deepEqual([only(w, "Moss"), only(w, "Clark")], [["Moss is due to stop"], []]);
});

test("a car that is out of the race is not due to stop", async () => {
    const w = await world();
    w.run(30000);
    w.race.cars[0].status = "dnf";
    w.lap(20);
    w.run(60000);
    assert.deepEqual([only(w, "Moss"), only(w, "Clark")], [[], ["Clark is due to stop"]]);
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

test("our tips wait while the typing row or a panel is open and come right after", async () => {
    const mp = (name) => fs.readFileSync(path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer/mp", name), "utf8");
    for (const [open, file] of [[".mp-chat-quick", "chat.js"], [".mp-chat-panel", "chat.js"], [".mp-rc-panel", "race.js"]]) {
        assert.match(mp(file), new RegExp(`className: (Kit\\.cls\\()?"[^"]*\\b${open.slice(1)}"`));
        const page = [open];
        const w = await world({ page });
        w.run(30000);
        assert.deepEqual(w.shown, [], open);
        w.service.show("The game's own", 0, "", undefined, { description: "x" });
        assert.deepEqual(w.shown.splice(0), ["The game's own | x"]);
        page.length = 0;
        w.run(250);
        assert.deepEqual(w.shown, [START], open);
        page.push(open);
        w.lap(20);
        w.run(20000);
        assert.deepEqual(w.shown, [START], open);
        w.values["RaceSim/PlayerCar1/CarInteraction/pitStopState"] = 1;
        page.length = 0;
        w.run(250);
        assert.deepEqual(w.shown.slice(1).map((s) => s.split(" | ")[0]), ["Clark is due to stop"], open);
    }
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
