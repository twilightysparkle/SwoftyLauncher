import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const source = fs.readFileSync(path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer/mp/parts.js"), "utf8");
const GEARBOX = 2, FRONT_WING = 4;
const NAMES = { "[Part_Type_Gearbox]": "Gearbox", "[Part_Type_FrontWing]": "Front wing", "[MOSS]": "Moss" };

// A guest with both cars on the set-up page of the race. Every part of car 1 is item 10 and up, of car 2 item 30 and up.
async function world({ host = false, words = true, missing = null, view = "RaceWeekend", room = true, first = "PreSession" } = {}) {
    let module = null;
    let clock = 0;
    let jobs = [];
    let screen = null;
    let up = null;
    let held = 0;
    const logged = [];
    const values = { "Weekend/currentStage": 9, "Parts/missingPartsCar1": missing !== null, "Parts/missingPartsCar2": false,
        "RaceSim/PlayerCar1/driverIndex": 5, "RaceSim/PlayerCar2/driverIndex": 6, "DriverData/5/driverLastName": "[MOSS]", "DriverData/6/driverLastName": "Clark" };
    const put = (car, type, item) => { values[`Parts/Types/${type}/installedOnCar${car}Item`] = item; };
    for (let type = 0; type < 9; type++) {
        put(1, type, type === missing ? null : 10 + type);
        put(2, type, 30 + type);
    }
    const h = (type, props, ...children) => ({ type, props: { ...props, children: children.flat() } });
    const Kit = { h, Text: "Text", use: () => { held++; return () => { held--; }; } };
    const Native = { create: () => ({ watchScreen: (fn) => { screen = fn; fn({ name: first }); }, remove() { screen = null; } }) };
    vm.runInNewContext(source, {
        define: (_d, f) => { module = f(Native, Kit); },
        setTimeout: (f, ms) => { const job = { f, at: clock + ms }; jobs.push(job); return job; },
        clearTimeout: (job) => { jobs = jobs.filter((j) => j !== job); }
    });
    const live = { race: {}, me: "u2", members: [{ id: "u2", host }] };
    const race = { session: { inSession: false } };
    const read = (tree) => (typeof tree === "string" ? [tree] : (tree.props.children || []).flatMap(read));
    const std = { screen: { view }, race, log: { info: (m) => logged.push(m) },
        css: () => { held++; return { remove: () => { held--; } }; },
        ui: { mount(_where, type, props) {
            const show = (p) => read(type(p).props.children.length ? type(p) : "");
            up = show(props);
            return { update: (p) => { up = show(p); }, remove: () => { up = null; } };
        } },
        game: {
            data: { get: (p, name, other) => values[p.concat(name).join("/")] ?? other },
            require: () => (words ? Promise.resolve({ translate: (k) => NAMES[k] || k }) : Promise.reject(new Error("not there")))
        } };
    const undo = module.mount(std, { get: () => ({ live: room ? live : null }) });
    await new Promise(setImmediate);
    const w = { values, put, live, race, undo, module, logged, goes: (name) => screen({ name }), waits: () => jobs.length, held: () => held,
        up: () => up,
        run(seconds) {
            for (let i = 0; i < seconds; i++) {
                clock += 1000;
                const due = jobs.filter((j) => j.at <= clock);
                jobs = jobs.filter((j) => j.at > clock);
                due.forEach((j) => j.f());
            }
        } };
    w.run(3);
    return w;
}

const STAYS = "Parts you change now stay in your game only, not in the race.";

test("the warning stays for as long as a part a guest put on is on the car", async () => {
    const w = await world();
    assert.equal(w.up(), null);
    w.put(1, FRONT_WING, 77);
    w.run(2);
    assert.deepEqual(w.up(), ["Moss: Front wing", STAYS]);
    w.run(600);
    assert.deepEqual(w.up(), ["Moss: Front wing", STAYS]);
    w.put(2, GEARBOX, 78);
    w.run(2);
    assert.deepEqual(w.up(), ["Moss: Front wing", "Clark: Gearbox", STAYS]);
    w.put(1, FRONT_WING, 10 + FRONT_WING);
    w.put(2, GEARBOX, 30 + GEARBOX);
    w.run(2);
    assert.equal(w.up(), null);
    assert.equal(w.logged.length, 2);
});

test("it shows on the set-up page and in the warehouse, and on no other page", async () => {
    const w = await world();
    w.put(1, GEARBOX, 77);
    w.run(2);
    for (const name of ["Warehouse", "WarehousePowerTrainPart", "PreSession"]) {
        w.goes(name);
        assert.deepEqual(w.up(), ["Moss: Gearbox", STAYS], name);
    }
    for (const name of ["SessionOverview", "CarSetup", "PreSessionDriverSetup", "PostSession", "Race"]) {
        w.goes(name);
        assert.equal(w.up(), null, name);
    }
});

test("a part changed in the warehouse before the set-up page was ever open is warned about", async () => {
    const w = await world({ first: "Warehouse" });
    w.put(1, GEARBOX, 77);
    w.run(2);
    assert.deepEqual(w.up(), ["Moss: Gearbox", STAYS]);
    w.goes("PreSession");
    w.run(2);
    assert.deepEqual(w.up(), ["Moss: Gearbox", STAYS]);
});

test("it stays into the next session of the weekend, as after a sprint", async () => {
    const w = await world();
    w.put(1, GEARBOX, 77);
    w.run(2);
    w.race.session.inSession = true;
    w.run(2);
    assert.equal(w.up(), null);
    w.race.session.inSession = false;
    w.values["Weekend/currentStage"] = 5;
    w.run(5);
    assert.deepEqual(w.up(), ["Moss: Gearbox", STAYS]);
    w.put(1, GEARBOX, 10 + GEARBOX);
    w.run(5);
    assert.equal(w.up(), null, "and the old part back is no change");
});

test("a career of the room takes the warning with it", async () => {
    const w = await world();
    w.put(1, GEARBOX, 77);
    w.run(2);
    w.live.members[0].career = "loading";
    w.run(2);
    assert.equal(w.up(), null);
    w.live.members[0].career = null;
    w.run(10);
    assert.equal(w.up(), null);
});

test("the host, a player outside a room or a weekend, and what a session or the next one brings are never warned", async () => {
    const quiet = async (how, change = () => { }) => {
        const w = await world(how);
        change(w);
        w.put(1, GEARBOX, 77);
        w.run(10);
        assert.equal(w.up(), null);
        return w;
    };
    await quiet({ host: true });
    await quiet({ room: false });
    await quiet({ view: "TeamManagement" });
    await quiet({}, (w) => { w.live.race = null; });
    await quiet({}, (w) => { w.live.not_live = "x"; });
    await quiet({}, (w) => { w.values["Weekend/currentStage"] = 10; });
    const run = await quiet({}, (w) => { w.race.session.inSession = true; });
    run.race.session.inSession = false;
    run.run(10);
    assert.equal(run.up(), null, "what the session left is where the next one starts from");
});

test("a part put where one was missing counts, one the game had not filled in yet and one taken off do not", async () => {
    const w = await world({ missing: GEARBOX });
    w.put(1, GEARBOX, 77);
    w.values["Parts/missingPartsCar1"] = false;
    w.run(5);
    assert.deepEqual(w.up(), ["Moss: Gearbox", STAYS]);
    const late = await world();
    late.values["Weekend/currentStage"] = 7;
    late.put(1, GEARBOX, -1);
    late.run(5);
    late.put(1, GEARBOX, 77);
    late.run(5);
    assert.equal(late.up(), null);
    late.put(1, GEARBOX, -1);
    late.run(5);
    assert.equal(late.up(), null);
    late.put(1, GEARBOX, 78);
    late.run(5);
    assert.deepEqual(late.up(), ["Moss: Gearbox", STAYS]);
});

test("without the game's words it still says which part, and nothing is left after its end", async () => {
    const w = await world({ words: false });
    w.put(2, FRONT_WING, 77);
    w.run(5);
    assert.deepEqual(w.up(), ["Clark: Front Wing", STAYS]);
    w.undo();
    assert.equal(w.up(), null);
    assert.equal(w.waits(), 0);
    assert.equal(w.held(), 0);
});

test("the warning is there in every language of the game", async () => {
    const { records } = JSON.parse(fs.readFileSync(path.join(here, "../registry/multiplayer.json"), "utf8"));
    const schema = JSON.parse(fs.readFileSync(path.join(here, "../../../std/schemas/string.json"), "utf8"));
    const { data } = records.find((r) => r.registry === "string" && r.key === "F1M_PART_STAYS");
    assert.deepEqual(Object.keys(data).sort(), Object.keys(schema.properties).filter((l) => l !== "when" && l !== "es-MX").sort());
    assert.equal(data.en, (await world()).module.model.STAYS);
});
