import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";
import { nativeModule } from "./native-module.mjs";

const mp = path.join(path.dirname(fileURLToPath(import.meta.url)), "../ui/swofty/addons/swofty.f1m-multiplayer/mp");
const load = (file, ...deps) => {
    let made = null;
    vm.runInNewContext(fs.readFileSync(path.join(mp, file), "utf8"), { define: (_d, f) => { made = f(...deps); }, Promise });
    return made;
};
const Native = nativeModule();
const Hub = load("hub.js", {}, {}, { model: {} }, Native, {}, {}, {});
const Here = load("here.js", Native, Hub);
const settle = () => new Promise(setImmediate);
const plain = (x) => JSON.parse(JSON.stringify(x));

function rig(view, host = true) {
    const names = { 0: "Dashboard", 1: "Inbox", 2: "Race", 4: "PostSession", 9: "SomethingNew" };
    const heard = [];
    const nav = { at: view === "RaceWeekend" ? 2 : 0, get: () => nav.at, onChange: { add: (f) => heard.push(f), remove: (f) => heard.splice(heard.indexOf(f), 1) } };
    let poll = null;
    let watch = null;
    const state = { link: { state: "open" }, live: { me: "a", members: [{ id: "a", host }] } };
    const session = { inSession: true, paused: false };
    const sent = [];
    const std = {
        screen: { view }, race: { session }, log: { warn() {} },
        game: { require: async (id) => (/Navigation$/.test(id) ? nav : { ScreenID: names }) },
        events: { on: (_n, f) => { poll = f; return { remove() { poll = null; } }; } },
    };
    const store = { get: () => state, watch: (select, fn) => { watch = { select, fn }; return () => { watch = null; }; } };
    const act = { here: (a) => { sent.push(plain(a)); return Promise.resolve({ ok: false }); } };
    const stop = Here.mount(std, store, act);
    return { sent, session, stop, heard, go: (id) => heard.slice().forEach((f) => f({ screenID: id })), poll: () => poll && poll(), again: () => watch.fn(), open: () => [poll, watch, heard.length] };
}

test("the hub's screens are told once each, and one we don't know is null", async () => {
    const r = rig("TeamManagement");
    assert.deepEqual(r.sent, [], "nothing before the game says where it is");
    await settle();
    r.go(1);
    r.go(1);
    r.go(9);
    assert.deepEqual(r.sent.map((x) => x.place), ["home", "inbox", null]);
    r.again();
    assert.equal(r.sent.length, 4, "told again after the link changed, though the call was refused before");
    r.stop();
    assert.deepEqual(r.open(), [null, null, 0]);
});

test("only the host's page tells a pause, and only when it changes", async () => {
    const r = rig("RaceWeekend");
    await settle();
    r.poll();
    r.session.paused = true;
    r.poll();
    r.poll();
    r.go(4);
    assert.deepEqual(r.sent, [{ place: "weekend", paused: false, step: null }, { place: "weekend", paused: false, step: "session" }, { place: "weekend", paused: true, step: "session" }, { place: "results", paused: true, step: "results" }]);
    const guest = rig("RaceWeekend", false);
    await settle();
    guest.session.paused = true;
    guest.poll();
    assert.deepEqual(guest.sent, [{ place: "weekend", paused: false, step: null }, { place: "weekend", paused: false, step: "session" }]);
});

test("a view of the game that isn't a screen of its own says nothing", () => {
    assert.deepEqual(rig("MinimapContent").sent, []);
});

test("each page of the weekend is told with what the player does there, by the game's own names", () => {
    const of = (view, ...names) => names.map((n) => Here.model.stepIn(view, n));
    assert.deepEqual(of("RaceWeekend", "SessionOptions", "SimulatingSessions", "SessionOverviewPreRace", "PreSession", "CarSetup", "PreSessionCarStrategy", "StrategyViewEditor", "WarehouseNewDesign"),
        ["options", "simulating", "overview", "setup", "setup", "setup", "setup", "setup"]);
    assert.deepEqual(of("RaceWeekend", "Race", "Practice", "PitOptions", "RaceIntroCinematics"), ["session", "session", "session", "session"]);
    assert.deepEqual(of("RaceWeekend", "PostSession", "PostPracticeSummary", "PostRaceSummaryPitStops", "Finances", "ConstructorStandings", "RaceOutroCinematics"), Array(6).fill("results"));
    assert.deepEqual(of("RaceWeekend", "None", "Replay", ""), [null, null, null]);
    assert.deepEqual(of("TeamManagement", "SponsorTargetsPreRaceDriver", "Dashboard"), ["targets", null]);
});
