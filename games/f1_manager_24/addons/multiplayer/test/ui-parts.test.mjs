import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";
import { Note } from "./note-module.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const source = fs.readFileSync(path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer/mp/parts.js"), "utf8");
const GEARBOX = 2, FRONT_WING = 4;
const NAMES = { "[Part_Type_Gearbox]": "Gearbox", "[Part_Type_FrontWing]": "Front wing", "[MOSS]": "Moss" };

// A guest with both cars on the set-up page of the race. Every part of car 1 is item 10 and up, of car 2 item 30 and up.
async function world({ host = false, queue = true, words = true, missing = null } = {}) {
    let module = null;
    let clock = 0;
    let jobs = [];
    let screen = null;
    const shown = [];
    const values = { "Weekend/currentStage": 9, "Parts/missingPartsCar1": missing !== null, "Parts/missingPartsCar2": false,
        "RaceSim/PlayerCar1/driverIndex": 5, "RaceSim/PlayerCar2/driverIndex": 6, "DriverData/5/driverLastName": "[MOSS]", "DriverData/6/driverLastName": "Clark" };
    const put = (car, type, item) => { values[`Parts/Types/${type}/installedOnCar${car}Item`] = item; };
    for (let type = 0; type < 9; type++) {
        put(1, type, type === missing ? null : 10 + type);
        put(2, type, 30 + type);
    }
    const Tell = { on: queue, say(args, still) { if (this.on) shown.push({ text: args[0] + " | " + args[4].description, still }); return this.on; } };
    const Native = { create: () => ({ watchScreen: (fn) => { screen = fn; fn({ name: "PreSession" }); }, remove() { screen = null; } }) };
    vm.runInNewContext(source, {
        define: (_d, f) => { module = f(Native, Note, Tell); },
        setTimeout: (f, ms) => { const job = { f, at: clock + ms }; jobs.push(job); return job; },
        clearTimeout: (job) => { jobs = jobs.filter((j) => j !== job); }
    });
    const live = { me: "a", race: {}, members: [{ id: "a", host }, { id: "b", host: !host }] };
    const race = { session: { inSession: false } };
    const std = { screen: { view: "RaceWeekend" }, race, log: { info() { } }, game: {
        data: { get: (p, name, other) => values[p.concat(name).join("/")] ?? other },
        require: () => (words ? Promise.resolve({ translate: (k) => NAMES[k] || k }) : Promise.reject(new Error("not there")))
    } };
    const undo = module.mount(std, { get: () => ({ live }) });
    await new Promise(setImmediate);
    const w = { shown, values, put, live, race, Tell, undo, module, goes: (name) => screen({ name }), waits: () => jobs.length,
        said: () => shown.map((s) => s.text),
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

const STAYS = "Only in your game, not in the race.";

test("a part a guest puts on a car is named once, by the game's own word for it", async () => {
    const w = await world();
    assert.deepEqual(w.said(), []);
    w.put(1, FRONT_WING, 77);
    w.run(20);
    assert.deepEqual(w.said(), ["Moss: Front wing | " + STAYS]);
    w.put(2, GEARBOX, 78);
    w.put(2, FRONT_WING, 79);
    w.run(20);
    assert.deepEqual(w.said().slice(1), ["Clark: Gearbox, Front wing | " + STAYS]);
});

test("the part from before says nothing, takes back what still waits, and a change after it is named again", async () => {
    const w = await world();
    w.put(1, FRONT_WING, 77);
    w.run(2);
    assert.equal(w.shown[0].still(), true);
    w.put(1, FRONT_WING, 10 + FRONT_WING);
    w.run(5);
    assert.equal(w.shown[0].still(), false);
    assert.equal(w.shown.length, 1);
    w.put(1, FRONT_WING, 77);
    w.run(5);
    assert.equal(w.shown.length, 2);
});

test("a change stays unsaid only until the toasts can take it", async () => {
    const w = await world({ queue: false });
    w.put(1, GEARBOX, 77);
    w.run(5);
    assert.deepEqual(w.said(), []);
    w.Tell.on = true;
    w.run(5);
    assert.deepEqual(w.said(), ["Moss: Gearbox | " + STAYS]);
});

test("a part put where one was missing is named, and one the game had not filled in yet is not", async () => {
    const w = await world({ missing: GEARBOX });
    w.put(1, GEARBOX, 77);
    w.values["Parts/missingPartsCar1"] = false;
    w.run(5);
    assert.deepEqual(w.said(), ["Moss: Gearbox | " + STAYS]);
    const late = await world();
    late.values["Weekend/currentStage"] = 7;
    late.put(1, GEARBOX, null);
    late.run(5);
    late.put(1, GEARBOX, 77);
    late.run(5);
    assert.deepEqual(late.said(), []);
});

// The game's page writes -1 for a slot without a part.
test("a part taken off says nothing", async () => {
    const w = await world();
    w.put(1, GEARBOX, -1);
    w.values["Parts/missingPartsCar1"] = true;
    w.run(10);
    assert.deepEqual(w.said(), []);
});

test("a part taken off and another one fitted is one change", async () => {
    const w = await world();
    w.put(1, GEARBOX, -1);
    w.values["Parts/missingPartsCar1"] = true;
    w.run(5);
    w.put(1, GEARBOX, 77);
    w.values["Parts/missingPartsCar1"] = false;
    w.run(10);
    assert.deepEqual(w.said(), ["Moss: Gearbox | " + STAYS]);
});

test("a slot at -1 that the game fills in later says nothing, and a change after that is named", async () => {
    const w = await world();
    w.values["Weekend/currentStage"] = 7;
    w.put(1, GEARBOX, -1);
    w.run(5);
    w.put(1, GEARBOX, 77);
    w.run(10);
    assert.deepEqual(w.said(), []);
    w.put(1, GEARBOX, 78);
    w.run(10);
    assert.deepEqual(w.said(), ["Moss: Gearbox | " + STAYS]);
});

test("a part fitted where -1 and the game's flag say that one is missing is named", async () => {
    const w = await world();
    w.values["Weekend/currentStage"] = 7;
    w.put(1, GEARBOX, -1);
    w.values["Parts/missingPartsCar1"] = true;
    w.run(5);
    w.put(1, GEARBOX, 77);
    w.values["Parts/missingPartsCar1"] = false;
    w.run(10);
    assert.deepEqual(w.said(), ["Moss: Gearbox | " + STAYS]);
});

test("the host, a session that runs, a career on its way and the next session's own parts are never told", async () => {
    const quiet = async (how, change) => {
        const w = await world(how);
        change(w);
        w.put(1, GEARBOX, 77);
        w.run(10);
        assert.deepEqual(w.said(), []);
        return w;
    };
    await quiet({ host: true }, () => { });
    await quiet({}, (w) => { w.live.not_live = "x"; });
    await quiet({}, (w) => { w.values["Weekend/currentStage"] = 10; });
    const run = await quiet({}, (w) => { w.race.session.inSession = true; });
    run.race.session.inSession = false;
    run.run(10);
    assert.deepEqual(run.said(), [], "what the session left is where the next one starts from");
    const loads = await quiet({}, (w) => { w.live.members[0].career = "loading"; });
    loads.live.members[0].career = null;
    loads.run(10);
    assert.deepEqual(loads.said(), []);
    loads.put(1, GEARBOX, 78);
    loads.run(5);
    assert.equal(loads.shown.length, 1);
});

test("without the game's words it still says which part, and nothing runs after its end", async () => {
    const w = await world({ words: false });
    w.put(2, FRONT_WING, 77);
    w.run(5);
    assert.deepEqual(w.said(), ["Clark: Front Wing | " + STAYS]);
    w.undo();
    assert.equal(w.waits(), 0);
    assert.equal(w.shown[0].still(), false);
});

test("the line is there in every language of the game and fits beside a long title", async () => {
    const { records } = JSON.parse(fs.readFileSync(path.join(here, "../registry/multiplayer.json"), "utf8"));
    const schema = JSON.parse(fs.readFileSync(path.join(here, "../../../std/schemas/string.json"), "utf8"));
    const { data } = records.find((r) => r.registry === "string" && r.key === "F1M_PART_STAYS");
    assert.deepEqual(Object.keys(data).sort(), Object.keys(schema.properties).filter((l) => l !== "when" && l !== "es-MX").sort());
    assert.equal(data.en, (await world()).module.model.STAYS);
    const title = Note.title("Hulkenberg: Front wing, Suspension, Gearbox");
    for (const [language, text] of Object.entries(data))
        assert.equal(Note.clip(title, text), text, language);
});
