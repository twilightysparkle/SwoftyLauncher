// Every room screen, in every room of test/rooms, reads only what a real room sends. The rooms here have every field a
// room has, and their sessions are objects, as the game says them.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";
import { createStage, loadModule } from "./ui-rules-stage.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer");
const mp = path.join(root, "mp");
const FREE = null;
const of = (names, more) => Object.assign(Object.fromEntries(names.split(" ").map((n) => [n, FREE])), more);

// What a room sends. FREE isn't looked into; [x] is a list of x.
const RACE = of("chooses in_session at_lights session_ready stage frames_stale session session_setup session_setup_off rate my_ask stands replays replay behind setup loading still_paused", {
    showing: of("shows"), rate_by: of("member asked_by at"), paused: of("by"), pause: of("on by who at why"), stand: of("clock why by who"), lights: of("waiting_for wait_until_ms"),
    follow: of("from to by step"), choice: of("id stage to by asked decided go"), scene: of("stage step"), result: of("stage rows"), together: of("results scene stage screen tab asked ready may_go tables", { left: [of("stage screen how")] }),
    asks: [of("member rate at")], orders: [of("id car stage command pressed_at state reason note at")], tyres: [of("car set left sets")],
    holds: of("go_on_after_ms let_go", { open: [of("by who why at")] }),
    gate: of("why session waiting_for not_here ready can_start_without can_stop stopped working wait_s wait_until_ms", { parts: [of("member car part why")] }),
});
const DOC = of("ui_off running link_code link_reason addons live_ready error", {
    link: of("state why"), transfer: of("got total"),
    room: of("code name host public user career career_key team names slot version sent unanswered ledger day newer_slot session merged teams away lost seated "
        + "team_names warnings edit editing edits addons days_in_place deals status at season_seen", { members: [of("user name host team base waiting")] }),
    live: of("phase not_live not_live_kind career_held looks own_career blocked blocked_kind looking undo_back me host_left", {
        paused: of("member name capability text"), final: of("stage state order career"), transfer: of("got total"), older: of("date room_date days"),
        members: [of("id name team host connected ready ping_ms blocked blocked_kind spectator where step career", { live: of("ok missing build") })],
        day: of("date season next next_race advancing waiting_for can_advance_without without_after_s without_at_ms auto keeps_sponsors", { entering: of("id step waiting_for go") }),
        deals: [of("id kind from to by terms note status revision agreed outcome closed_by expires_at weekends ref")],
        notices: [of("id kind text at reason")], topics: [of("id topic from from_id body at")], race: RACE,
    }),
});

// Read with something else in its place: hires are off in every room, a team's name comes from team_names first, and the
// launcher says before the game starts which addons differ.
const DOES_WITHOUT = ["live.hire_on", "live.members[].live.capabilities", "room.open_seats", "addons"];

const STAGES = { "Practice 1": 1, "Practice 2": 2, "Practice 3": 4, "Qualifying 1": 5, "Qualifying 2": 6, "Qualifying 3": 7, Race: 9, Sprint: 12 };
const runs = (name) => ({ advancing: false, build: "Steam 1.11.0", career_loaded: true, day: 45350, in_session: true, mode: "BP_RaceSimGameMode_C", saving: false,
    screen: "race_weekend", session_state: 1, team_id: 3, weekend_stage: STAGES[name] });

function Client() {
    let made = null;
    vm.runInNewContext(fs.readFileSync(path.join(root, "main.js"), "utf8"), { define: (_d, f) => { made = f(); }, Promise, setTimeout, clearTimeout });
    return new made.Client({});
}

// A sample room as a real one sends it: only its fields, all of them, and a session as an object.
function real(value, shape) {
    if (shape === FREE || value === null || value === undefined)
        return value === undefined ? null : value;
    if (Array.isArray(shape))
        return value.map((v) => real(v, shape[0]));
    return Object.fromEntries(Object.keys(shape).filter((k) => k in value || shape === RACE || shape === RACE.gate || shape === DOC.live)
        .map((k) => [k, k in value ? real(value[k], shape[k]) : Array.isArray(shape[k]) ? [] : null]));
}

function sent(doc) {
    const out = real(doc, DOC);
    const race = out.live && out.live.race;
    if (out.live)
        out.live.topics = (doc.topics || []).concat(out.live.topics);
    if (race && race.session) {
        assert.ok(STAGES[race.session], "a session of a real room: " + race.session);
        Object.assign(race, { stage: STAGES[race.session], in_session: true, session: runs(race.session) });
    }
    if (race && race.gate)
        race.gate.session = { session_type: STAGES[race.gate.session], stage: "P1" };
    return out;
}

// The state as the store gives it to the screens.
const STATE = of("bridge asked error busy ui_off link_code link_reason notices moment continued standings recap launch chat racecontrol", { room: DOC.room, link: DOC.link, live: DOC.live, topics: DOC.live.topics, transfer: DOC.live.transfer });

// Gives `value` with each read of a field no room sends put into `odd`.
function watcher(odd) {
    const kept = new WeakMap();
    const watched = (value, shape, at) => {
        if (!shape || !value || typeof value !== "object")
            return value;
        if (!kept.has(value))
            kept.set(value, new Proxy(Array.isArray(value) ? value.slice() : { ...value }, {
                get(target, key) {
                    const is = target[key];
                    if (typeof key !== "string" || typeof is === "function" || Array.isArray(shape) && !/^\d+$/.test(key))
                        return is;
                    const name = Array.isArray(shape) ? at + "[]" : (at ? at + "." : "") + key;
                    const part = Array.isArray(shape) ? shape[0] : shape[key];
                    if (part === undefined && key !== "toJSON")
                        odd.add(name);
                    return watched(is, part, name);
                },
            }));
        return kept.get(value);
    };
    return (state, by) => {
        const steps = by.split(".").filter(Boolean);
        return watched(state, steps.reduce((s, k) => (s ? s[k] : FREE), STATE), by);
    };
}

const rooms = fs.readdirSync(path.join(here, "rooms")).filter((f) => f.endsWith(".json")).sort()
    .map((f) => [f.slice(0, -5), JSON.parse(fs.readFileSync(path.join(here, "rooms", f), "utf8"))]).filter(([, r]) => r.doc);

function strange(value, shape, at) {
    if (!shape || !value || typeof value !== "object")
        return [];
    if (Array.isArray(shape))
        return value.flatMap((v) => strange(v, shape[0], at + "[]"));
    return Object.keys(value).flatMap((k) => (k in shape ? strange(value[k], shape[k], (at ? at + "." : "") + k) : [(at ? at + "." : "") + k]));
}

test("the sample rooms have no field a real room doesn't send", () => {
    const launchers = ["topics", "room.team_name", "room.open_seats", "room.live", "room.members[].team_name", "room.members[].standing"];
    for (const [name, room] of rooms)
        assert.deepEqual(strange(room.doc, DOC, "").filter((f) => !launchers.includes(f)), [], name);
});

for (const file of fs.readdirSync(mp).filter((f) => f.endsWith(".js")).sort()) {
    const lane = file.slice(0, -3);
    test(lane + " reads only what a real room sends", async () => {
        const odd = new Set();
        for (const [name, room] of rooms) {
            const client = Client();
            client.take(sent(room.doc));
            const race = (client.doc.live && client.doc.live.race) || {};
            for (const session of [race.session, race.gate && race.gate.session])
                assert.ok(!session || typeof session === "string", name + ": the screens get a session's name");
            const stage = createStage({ room: { ...room, doc: client.doc }, seen: watcher(odd) });
            const m = loadModule(mp, lane, stage);
            if (typeof m.mount !== "function")
                return;
            m.mount(stage.std, stage.store, stage.act);
            await stage.run(3000);
            for (const screen of ["mainmenu", "hub", "weekend", "other"]) {
                stage.go(screen);
                await stage.run(1500);
                assert.doesNotMatch(stage.text(), /\[object|undefined|NaN/, name + " on " + screen);
            }
            // The game's own pages of a session aren't on this stage, so what the room makes of them is asked for.
            const pick = m.model && m.model.pickState;
            const stages = (/^(?:options|waiting)$/.test(lane) && client.doc.live) ? [1, 9] : [];
            for (const stageNo of stages)
                for (const screen of ["SetupCars", "SessionOptions"]) {
                    const at = { view: "RaceWeekend", screen, stage: stageNo, order: null, kept: false, silent: false, raceView: false };
                    for (const f of ["scene", "view", "button", "choice", "reminder"].filter((n) => m.model[n]))
                        for (const state of [pick(stage.store.get())].concat(lane === "waiting" ? [stage.store.get()] : []))
                            assert.doesNotMatch(JSON.stringify(m.model[f](state, at)) || "", /\[object/, name + ": " + f);
                }
            assert.deepEqual(stage.errors, [], name);
        }
        assert.deepEqual([...odd].filter((f) => !DOES_WITHOUT.includes(f)).sort(), []);
    });
}

test("the screens hear how much of the host's career has arrived", () => {
    const stage = createStage({ room: { doc: { room: { code: "F1-T3ST42" }, live: { me: "a", members: [], notices: [] }, transfer: { got: 1, total: 4 } } } });
    loadModule(mp, "link", stage);
    assert.deepEqual({ ...stage.store.get().transfer }, { got: 1, total: 4 });
});

test("a page that starts late still has the reports the room had before", () => {
    const client = Client();
    const got = [];
    client.topicIds = {};
    client.rc = { receive: (topic, body, from) => got.push([topic, body.car, from]) };
    const doc = { room: { code: "F1-T3ST42" }, live: { members: [], notices: [], topics: [{ id: 4, topic: "racecontrol.report", from: "Ash", body: { id: 1, car: 7 }, at: 1 }] } };
    client.take(doc);
    client.take(doc);
    assert.deepEqual(got, [["racecontrol.report", 7, "Ash"]]);
});
