import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";
import { Words } from "./words-module.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const source = fs.readFileSync(path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer/main.js"), "utf8");

function addon() {
    let factory = null;
    vm.runInNewContext(source, { define: (_deps, f) => { factory = f; }, Promise, setTimeout, clearTimeout });
    return factory();
}

const { notLiveLine, lineText, screensOff, shareSwitch, aloneText, Client } = addon();

test("a room that isn't live yet says who it waits for and why", () => {
    const members = [{ id: "h", host: true }, { id: "m", host: false }];
    const why = "the host's game hasn't started the room's live session yet";
    const member = notLiveLine({ me: "m", members, not_live: why });
    assert.match(member, /^Waiting for the host's game to play the room live \(the host's game hasn't started/);
    assert.match(member, /Continue waits/);
    const host = notLiveLine({ me: "h", members, not_live: "the room has no key yet" });
    assert.equal(host, "Your game isn't playing the room live yet (the room has no key yet). Close the game and press Play on the room page.");
});

test("a session start held for the room is let go once the room is left, closed or without a launcher", () => {
    const enter = () => {
        const w = { released: 0 };
        const gate = {
            held: true, release: () => { w.released += 1; gate.held = false; return Promise.resolve({}); },
            onStartPressed: () => {}, onPreSession: () => {}, onAlone: (fn) => { w.alone = fn; },
        };
        const socket = { on: () => {}, call: () => Promise.resolve(null) };
        w.client = new Client({ gate, native: { plugin: () => socket } });
        w.gate = gate;
        return w;
    };
    const live = { me: "a", members: [] };
    const room = { code: "F1-ABCD" };
    for (const doc of [{ room: null, link: null, live: null }, { room, link: { state: "closed" }, live }]) {
        const w = enter();
        w.client.take({ room, link: { state: "live" }, live }, true);
        w.client.take({ error: "The launcher is busy." }, false);
        w.client.take({ room, link: { state: "retrying" }, live: null }, true);
        assert.equal(w.released, 0, "a room that is only out of reach keeps it");
        assert.equal(aloneText(w.client, Date.now()), null);
        w.client.take(doc, true);
        w.client.take(doc, true);
        assert.equal(w.released, 1);
        assert.equal(aloneText(w.client, Date.now()), "The room is gone. You can go on alone.");
        assert.equal(aloneText(w.client, Date.now() + 20000), null);
        w.gate.held = false;
    }
    const w = enter();
    w.alone();
    assert.equal(aloneText(w.client, Date.now()), "The room is gone. You can go on alone.");
    const quiet = enter();
    quiet.gate.held = false;
    quiet.client.take({ room: null }, true);
    assert.equal(aloneText(quiet.client, Date.now()), null, "nothing is said when no start was held");
});

// A page the room asks to press a start again, with a clock of its own. `mounts`: module again is there now.
function pressing() {
    const w = { time: 1000, timers: [], on: {}, calls: [], did: [], log: [] };
    const globals = {
        Date: { now: () => w.time }, Promise,
        setTimeout: (fn, ms) => { const t = { fn, at: w.time + ms }; w.timers.push(t); return t; },
        clearTimeout: (t) => { w.timers = w.timers.filter((x) => x !== t); },
    };
    w.pass = (ms) => {
        w.time += ms;
        const due = w.timers.filter((t) => t.at <= w.time);
        w.timers = w.timers.filter((t) => t.at > w.time);
        due.forEach((t) => t.fn());
    };
    let factory = null;
    vm.runInNewContext(source, { define: (_deps, f) => { factory = f; }, ...globals });
    const socket = { on: (name, fn) => { w.on[name] = fn; }, call: (method, args) => { w.calls.push([method, JSON.parse(JSON.stringify(args))]); return Promise.resolve(null); } };
    const gate = { held: true, drop: () => { w.did.push("gate"); return Promise.resolve({}); }, release: () => Promise.resolve({}), onStartPressed: (fn) => { w.press = fn; }, onPreSession: () => {} };
    w.client = new (factory().Client)({ gate, native: { plugin: () => socket }, log: { info: (l) => w.log.push(l), warn: () => {}, error: () => {} } });
    w.calls.length = 0;
    w.asks = (stage) => w.on["gate.again"]({ session_type: stage });
    w.mounts = () => w.client.takeAgain({ ask: (d) => w.did.push(["ask", d.session_type]), drop: () => w.did.push("drop"), seen: () => ({ cars: [1, 2] }) });
    return w;
}

test("a start the room wants pressed again goes to its module, which also says how the cars are", () => {
    const w = pressing();
    w.press({ session_type: 6 });
    const gone = w.mounts();
    w.press({ session_type: 6 });
    w.asks(6);
    w.on["gate.drop"]();
    w.pass(60000);
    assert.deepEqual(w.calls, [["gate.start_pressed", { session_type: 6 }], ["gate.start_pressed", { session_type: 6, cars: [1, 2] }]]);
    assert.deepEqual(w.did, [["ask", 6], "drop", "gate"]);
    gone();
    w.press({ session_type: 6 });
    assert.deepEqual(w.calls[2], ["gate.start_pressed", { session_type: 6 }]);
});

test("a start wanted again before its module is there is kept for it, the newest one, once", () => {
    const w = pressing();
    w.asks(5);
    w.pass(4000);
    w.asks(6);
    w.pass(4000);
    assert.deepEqual([w.did, w.calls], [[], []]);
    w.mounts();
    w.pass(60000);
    assert.deepEqual([w.did, w.calls], [[["ask", 6]], []]);
    assert.ok(w.log.some((l) => l.includes("before the page was ready")) && w.log.some((l) => l.includes("8000 ms after")), String(w.log));
});

test("without its module the room hears once that the start isn't pressed again", () => {
    const w = pressing();
    w.asks(6);
    w.pass(5000);
    w.asks(6);
    w.pass(4999);
    assert.deepEqual(w.calls, []);
    w.pass(1);
    assert.deepEqual(w.calls, [["gate.not_again", { why: "unread" }]]);
    w.mounts();
    w.pass(60000);
    assert.deepEqual([w.did, w.calls.length], [[], 1]);
});

test("a kept word goes with the room's drop, the room itself and the player's own press", () => {
    const ends = [(w) => w.on["gate.drop"](), (w) => w.client.take({ room: null, link: null, live: null }, true), (w) => w.press({ session_type: 6 })];
    for (const end of ends) {
        const w = pressing();
        w.asks(6);
        end(w);
        w.mounts();
        w.pass(60000);
        assert.deepEqual(w.did.filter((d) => d !== "gate"), [], String(end));
        assert.ok(!w.calls.some(([method]) => method === "gate.not_again"), String(end));
    }
});

test("the room's list turns screens off next to the player's own option", () => {
    const names = (option, doc) => screensOff({ option: () => option }, doc).split(/\s+/).filter(Boolean);
    assert.deepEqual(names("", { ui_off: "menu" }), ["menu"]);
    assert.deepEqual(names("without", { ui_off: "menu" }), ["without", "menu"]);
    assert.deepEqual(names("", null), []);
});

test("a word in the same lists turns off what the core shares by itself, again on every new connection", async () => {
    const calls = [], warned = [];
    let words = "", opened = null, answer = { status: "ok" };
    const std = {
        log: { warn: (line) => warned.push(line) },
        native: { available: true, on: (name, fn) => { assert.equal(name, "connection"); opened = fn; }, call: (...a) => { calls.push(JSON.stringify(a)); return Promise.resolve(answer); } }
    };
    const said = () => calls.splice(0);
    const call = (name, on) => JSON.stringify(["race.puppet", name, { on }]);
    const sync = shareSwitch(std, () => words);
    assert.deepEqual(said(), [], "nothing is asked while nothing is off");
    words = "chat knowledge,laps";
    sync();
    sync();
    assert.deepEqual(said(), [call("knowledge", false), call("laps", false)]);
    words = "laps replay";
    sync();
    assert.deepEqual(said(), [call("knowledge", true)]);
    std.native.available = false;
    opened({ available: false });
    sync();
    assert.deepEqual(said(), []);
    std.native.available = true;
    opened({ available: true });
    assert.deepEqual(said(), [call("laps", false)]);
    words = "messages replays";
    sync();
    assert.deepEqual(said(), [call("messages", false), call("laps", true), call("replays", false)]);
    answer = { status: "unavailable", reason: "not proven" };
    words += " knowledge";
    sync();
    sync();
    await new Promise((r) => setTimeout(r));
    assert.deepEqual(said(), [call("knowledge", false)], "a core that keeps it off itself is asked once");
    assert.deepEqual(warned, [], "and nothing is said about it");
    answer = { status: "refused", reason: "no" };
    words = "";
    sync();
    await new Promise((r) => setTimeout(r));
    assert.equal(warned.length, 3);
});

test("a guest can always answer the game's radio question, which pauses their game until it is answered", () => {
    const css = fs.readFileSync(path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer/main.css"), "utf8");
    assert.doesNotMatch(css, /TeamCommSkin/);
    assert.doesNotMatch(source, /TeamCommSkin/);
});

test("the race page has no orders of its own: those would change the guest's own game and never reach the host's", () => {
    assert.doesNotMatch(source, /"race\.control"/);
});

test("the room has no page in the SWOFTY menu, and nothing sends a player to one", () => {
    const root = path.join(here, "..");
    const registry = JSON.parse(fs.readFileSync(path.join(root, "registry/multiplayer.json"), "utf8"));
    assert.deepEqual(registry.records.filter((r) => !["option", "string"].includes(r.registry)), []);
    assert.deepEqual(registry.records.filter((r) => r.registry === "string" && !r.key.startsWith("F1M_")), [], "no text of the game's own is replaced");
    const ui = path.join(root, "ui/swofty/addons/swofty.f1m-multiplayer");
    for (const f of ["main.js", ...fs.readdirSync(path.join(ui, "mp")).filter((n) => n.endsWith(".js")).map((n) => "mp/" + n)])
        assert.doesNotMatch(fs.readFileSync(path.join(ui, f), "utf8"), /Multiplayer page|MultiplayerPage/, f);
    assert.equal(lineText({ older: { date: "2024-02-18", room_date: "2024-02-28", days: 10 } }), null, "the message box asks, not the line");
});

// The session objects of a real room: the state of the host's game while a session runs, its page's press for an open start.
const HOSTS = (stage) => ({ advancing: false, build: "Steam 1.11.0", career_loaded: true, day: 45350, in_session: true, mode: "BP_RaceSimGameMode_C",
    saving: false, screen: "race_weekend", session_state: 1, team_id: 3, weekend_stage: stage });

test("the session of a real room reaches every page as a name, and the guest's session options follow it", () => {
    const load = (file, ...deps) => {
        let made = null;
        vm.runInNewContext(fs.readFileSync(path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer/mp", file), "utf8"), { define: (_d, f) => { made = f(...deps); }, setTimeout, clearTimeout });
        return made;
    };
    const kit = { names: (all) => all.join(" and ") };
    const Waiting = load("waiting.js", kit, {}, {}, {}, Words);
    const { model } = load("options.js", kit, {}, Waiting);
    const members = [{ id: "h", name: "Jo", host: true, connected: true }, { id: "a", name: "Ari", connected: true }];
    const NAMES = { 1: "Practice 1", 2: "Practice 2", 4: "Practice 3", 5: "Qualifying 1", 6: "Qualifying 2", 7: "Qualifying 3", 9: "Race",
        12: "Sprint", 14: "Sprint Qualifying 1", 15: "Sprint Qualifying 2", 16: "Sprint Qualifying 3" };
    for (const stage of Object.keys(NAMES).map(Number)) {
        const client = new Client({});
        const at = { view: "RaceWeekend", screen: "SessionOptions", stage, order: null, kept: false, silent: false };
        const see = (race) => {
            client.take({ room: { code: "F1-ABCD" }, link: { state: "live" }, live: { me: "a", members, race: { stage, ...race } } }, true);
            return model.scene(model.pickState({ ...client.doc, topics: [], notices: [] }), at);
        };
        const open = see({ in_session: false, session: null, gate: { session: { session_type: stage, stage: "P1" }, waiting_for: ["a"], parts: [] } });
        assert.equal(client.doc.live.race.gate.session, NAMES[stage]);
        assert.equal(open.enter, "start", NAMES[stage]);
        const runs = see({ in_session: true, session: HOSTS(stage), gate: null });
        assert.equal(client.doc.live.race.session, NAMES[stage]);
        assert.equal(runs.enter, "session", NAMES[stage]);
        assert.equal(Waiting.model.stageOf(client.doc.live.race.session), stage);
    }
    const client = new Client({});
    client.take({ room: {}, live: { me: "a", members, race: { session: HOSTS(0), gate: null } } }, true);
    assert.equal(client.doc.live.race.session, "The session");
    client.take({ room: {}, live: { me: "a", members, race: { session: null, gate: null } } }, true);
    assert.equal(client.doc.live.race.session, null);
});
