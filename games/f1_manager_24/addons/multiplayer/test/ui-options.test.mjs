import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";
import { focusable, nativeModule } from "./native-module.mjs";
import { Words } from "./words-module.mjs";

const mp = path.join(path.dirname(fileURLToPath(import.meta.url)), "../ui/swofty/addons/swofty.f1m-multiplayer/mp");
const h = (type, props, ...kids) => ({ nodeName: type, attributes: props || {}, children: kids.flat(9).filter((k) => k !== null && k !== undefined && k !== false) });
const Kit = { h, Text: "text", Button: "button", use: () => () => {}, names: (all) => all.join(" and "), cls: (...a) => a.filter(Boolean).join(" "), model: { gameText: (t) => t } };
const NAMES = { 0: "PreSession", 2: "Race", 4: "PostSession", 8: "SessionOverview", 24: "SessionOptions", 34: "SimulatingSessions", 40: "Warehouse" };
const ID = Object.fromEntries(Object.entries(NAMES).map(([id, name]) => [name, Number(id)]));
const FIA = "racecontrol.fia";
const settle = () => new Promise(setImmediate);
const plain = (x) => JSON.parse(JSON.stringify(x));

const JO = { id: "h", name: "Jo", team: 1, host: true, connected: true };
const ARI = { id: "a", name: "Ari", team: 2, connected: true };
const BO = { id: "b", name: "Bo", team: 3, connected: true };

function state(me, race, live, extra) {
    return { room: { code: "ABC" }, link: { state: "live" }, topics: [], notices: [],
        live: { me, members: [JO, ARI], race: race === null ? null : { session: null, gate: null, in_session: false, ...race }, ...live }, ...extra };
}
const gate = (stage) => ({ gate: { session: { session_type: stage }, waiting_for: ["a"], parts: [], ready: false, can_start_without: [] } });
const runs = (stage) => ({ session: { session_type: stage }, in_session: true });
const word = (choice, stage = 1, id = 1) => ({ topics: [{ id, topic: FIA, body: { text: "x", weekend: { id: String(id), stage, choice } } }] });

const COMPLETE = {};
for (const n of [1, 2])
    Object.assign(COMPLETE, {
        ["Parts.missingPartsCar" + n]: false, ["Parts.powertrainPartViolatesPenaltyCar" + n]: false,
        [`RaceSim.PlayerCar${n}.index`]: n + 3, [`RaceSim.PlayerCar${n}.driverIndex`]: n + 5, [`DriverData.${n + 5}.driverInjured`]: false,
        [`Weekend.TyreSets.${n + 3}.activeTyreSet`]: 0, [`RaceSim.CarStrategies.${n + 3}.currentSelectedStrategy`]: 5, [`RaceSim.CarStrategies.${n + 3}.5.Current.Stints.0.tyreType`]: 1,
    });

function world(first, opts) {
    const o = { stage: 1, screen: "SessionOptions", ...opts };
    const w = { time: 0, timers: [], sent: [], votes: [], events: [], said: [], closed: 0, accept: true };
    // The game's open layers: { p: priority, says: a tutorial that speaks }.
    w.layers = [];
    const layer = (l) => ({ getAttribute: () => String(l.p), getElementsByClassName: () => (l.says ? [{}] : []) });
    const globals = {
        document: { getElementsByClassName: () => [{ children: w.layers.map(layer) }], getElementsByTagName: () => [] },
        Promise, Date: { now: () => w.time },
        setTimeout: (fn, ms) => { const t = { fn, at: w.time + ms }; w.timers.push(t); return t; },
        clearTimeout: (t) => { w.timers = w.timers.filter((x) => x !== t); },
    };
    const load = (file, ...deps) => {
        let made = null;
        vm.runInNewContext(fs.readFileSync(path.join(mp, file), "utf8"), { ...globals, define: (_d, f) => { made = f(...deps); } });
        return made;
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
    const Native = nativeModule();
    const Waiting = load("waiting.js", Kit, {}, Native, {}, Words);
    w.band = Waiting.band;
    const Lane = load("options.js", Kit, Native, Waiting, Words);
    w.model = Lane.model;
    // The parts of the game's page that count here; its "Manage session" ends in onConfirmGoTo(true).
    class SessionOptions {
        constructor() { this.props = {}; this.state = { canSimulate: true, canSkipEvent: true, skipEventTargetStage: 5 }; this.base = {}; }
        onConfirmGoTo(closed) { w.events.push(["PlayOrSimClosed", closed]); }
        onCloseDialogs() { w.closed += 1; }
        onConfirmQuickSim = (closed) => { w.events.push(["quick", closed]); };
        onConfirmSimEvent = (closed) => { w.events.push(["event", closed]); };
        onConfirmSimToRace = (closed) => { w.events.push(["race", closed]); };
        forceUpdate() { w.tree = this.render(this.props, this.state); }
        render(_props, s) {
            const buttons = h("Buttons", { showGoToDialog() {}, showQuickSimDialog() {}, canSimulate: s.canSimulate, canSkipEvent: s.canSkipEvent });
            return h("div", { className: "SessionOptions_root" }, h("header", { onBack() {} }),
                h("div", { className: "SessionOptions_content" }, h("div", { className: "SessionOptions_header" }), buttons, h("status")));
        }
    }
    // The game's set-up page: its start is onAdvanceNext.
    class PreSessionView {
        constructor() { this.props = {}; this.state = {}; this.base = {}; }
        onAdvanceNext() { w.events.push(["start", w.time]); }
        forceUpdate() { w.tree = this.render(this.props, this.state); }
        render() { return h("div", { className: "PreSessionView_root" }, h("div", { className: "PreSessionView_infoPanel" }, "stock")); }
    }
    class Continue { render(props) { return props; } forceUpdate() {} }
    const heard = [];
    const nav = { at: ID[o.screen], get: () => nav.at, onChange: { add: (f) => heard.push(f), remove: (f) => heard.splice(heard.indexOf(f), 1) } };
    let onStage = null;
    let watch = null;
    w.now = first;
    w.stage = o.stage;
    w.data = { ...COMPLETE };
    w.gate = { kept: false, held: true, needs: () => [], onStartPressed: (f) => { w.press = () => { w.gate.kept = true; f({}); }; return { remove() { w.press = null; } }; } };
    const std = {
        gate: w.gate, events: { on: () => ({ remove() {} }) }, preact: { Component: class {} },
        h, screen: { view: o.view || "RaceWeekend", weekend: o.screen }, log: { warn: (...a) => w.said.push(a.join(" ")) },
        game: {
            require: async (id) => (/Navigation$/.test(id) ? nav : /Screens$/.test(id) ? { ScreenID: NAMES } : /PreSessionView/.test(id) ? { PreSessionView: focusable(PreSessionView, h) } : /ContinueButton/.test(id) ? { _ContinueButton: Continue } : { SessionOptions }),
            data: { get: (c, k, or) => (k === "currentStage" ? w.stage : k === "weekendStageOrder" ? o.order || null : ([...c, k].join(".") in w.data ? w.data[[...c, k].join(".")] : or)), watch: (_c, _k, fn) => { onStage = fn; return { remove() { onStage = null; } }; } },
        },
    };
    const store = { get: () => w.now, watch: (pick, fn) => { watch = () => fn(plain(pick(w.now))); watch(); return () => { watch = null; }; } };
    const act = { choice: (c) => { w.votes.push(plain(c)); return Promise.resolve({ ok: w.accept }); }, topic: (t) => { w.sent.push(plain(t)); return Promise.resolve({ ok: w.accept }); } };
    const stopWaiting = o.waiting ? Waiting.mount(std, { get: () => w.now, watch: () => () => {} }, act) : () => {};
    let stop = Lane.mount(std, store, act);
    // The room goes and comes back: the loader takes the screen out and puts it in again.
    w.again = async () => { stop(); stop = Lane.mount(std, store, act); await settle(); w.page.forceUpdate(); };
    w.stop = () => { stop(); stopWaiting(); };
    w.label = () => { const b = Waiting.model.button(Waiting.model.pickState(w.now), { view: "RaceWeekend", screen: "PreSession", stage: w.stage, order: o.order || null, kept: false }); return b && (b.label || b.subLabel); };
    w.set = (s) => { w.now = s; watch(); };
    w.next = (stage) => { w.stage = stage; onStage(stage); };
    // The game takes the page away before the next one comes, as its navigation does.
    w.go = (screen) => { nav.at = ID[screen]; heard.slice().forEach((f) => f({ screenID: ID[screen] })); w.page = screen === "SessionOptions" ? new SessionOptions() : screen === "PreSession" ? new PreSessionView() : null; if (w.page) w.page.forceUpdate(); };
    w.open = () => [heard.length, onStage, watch, w.timers.length];
    w.stopButton = () => { w.page.forceUpdate(); const b = w.tree.children[0].children[1]; return b ? b.children[0].attributes : null; };
    w.ready = async () => { await settle(); if (o.screen === "PreSession") { w.page = new PreSessionView(); w.page.forceUpdate(); await settle(); } if (o.screen === "SessionOptions") { w.page = new SessionOptions(); w.page.forceUpdate(); } return w; };
    w.kids = () => { w.page.forceUpdate(); return w.tree.children[1].children; };
    w.text = () => { const b = w.kids()[1]; return b.attributes.className === "f1m-options" ? b.children[0].children[0] : null; };
    return w;
}

test("before the host has chosen the guest waits calmly: no button of the page is left, and nothing tells him to press", async () => {
    const w = await world(state("a")).ready();
    assert.equal(w.text(), "Waiting for Jo to start Practice 1");
    assert.equal(w.kids().length, 3, "the heading and the status bar stay");
    w.pass(600000);
    assert.deepEqual(w.events, []);
    assert.equal(w.band.up, true, "the room's line has nothing to add");
    w.stop();
    assert.equal(w.kids()[1].nodeName, "Buttons");
    assert.deepEqual(w.open(), [0, null, null, 0]);
    assert.deepEqual(w.said, []);
});

test("a host who is back in the career is not said to be about to start: the guest reads that the host has to come first", async () => {
    const host = (where) => ({ members: [{ ...JO, where }, { ...ARI, where: "weekend" }] });
    const w = await world(state("a", null, host("weekend"))).ready();
    assert.equal(w.text(), "Waiting for Jo to start Practice 1");
    for (const where of ["home", "calendar", "preseason"]) {
        w.set(state("a", null, host(where)));
        assert.equal(w.text(), "Waiting for Jo to enter the race weekend", where);
    }
    for (const where of ["weekend", "results", "loading", null, undefined]) {
        w.set(state("a", null, host(where)));
        assert.equal(w.text(), "Waiting for Jo to start Practice 1", String(where));
    }
    w.set(state("a", null, host("home"), word("manage")));
    assert.equal(w.text(), "Waiting for Jo to enter the race weekend", "a choice from before the host left counts no more");
    w.pass(600000);
    assert.deepEqual(w.events, []);
    w.set(state("a", gate(1), host("home")));
    assert.equal(w.text(), "Joining Practice 1", "an open start says more than a place that is told late");
    w.stop();
});

test("the host manages the session: the guest's page does what its own Manage session does, once", async () => {
    for (const [s, why] of [[state("a", {}, {}, word("manage")), "the host's word"], [state("a", gate(1)), "the open start"], [state("a", runs(1)), "the running session"]]) {
        const w = await world(state("a")).ready();
        w.set(s);
        assert.equal(w.text(), "Joining Practice 1", why);
        w.pass(600);
        assert.deepEqual(w.events, [], "the page takes nothing in its first half second");
        w.pass(200);
        assert.deepEqual(w.events, [["PlayOrSimClosed", true]], why);
        w.go("PreSession");
        w.pass(600000);
        assert.equal(w.events.filter((e) => e[0] === "PlayOrSimClosed").length, 1);
        assert.equal(w.band.up, false);
        w.stop();
    }
});

test("a guest who comes later than the host, or comes back, goes on at once", async () => {
    const w = await world(state("a", gate(1)), { screen: "SessionOverview" }).ready();
    w.pass(5000);
    assert.deepEqual(w.events, [], "only from the session options");
    w.go("SessionOptions");
    w.pass(800);
    assert.equal(w.events.length, 1);
    w.stop();
});

test("his own Back to the page leaves him Manage session, but no simulating, until the host goes on", async () => {
    const w = await world(state("a", {}, {}, word("manage"))).ready();
    w.pass(800);
    w.go("PreSession");
    w.go("SessionOptions");
    w.pass(60000);
    assert.equal(w.events.length, 1, "he isn't thrown out again");
    const { canSimulate, canSkipEvent, showGoToDialog } = w.kids()[1].attributes;
    assert.deepEqual([canSimulate, canSkipEvent, typeof showGoToDialog], [false, false, "function"]);
    w.set(state("a", gate(1), {}, word("manage")));
    w.pass(800);
    assert.equal(w.events.length, 2, "now the room waits for him");
    w.stop();
});

test("the host goes back and chooses again", async () => {
    const w = await world(state("a", {}, {}, word("manage"))).ready();
    w.set(state("a", {}, {}, word(null, 1, 2)));
    w.pass(5000);
    assert.deepEqual(w.events, []);
    assert.equal(w.text(), "Waiting for Jo to start Practice 1");
    w.set(state("a", {}, {}, word("simulate", 1, 3)));
    assert.equal(w.text(), "Jo is simulating Practice 1");
    w.set(state("a", {}, {}, word("manage", 1, 4)));
    w.pass(800);
    assert.equal(w.events.length, 1);
    w.stop();
});

test("the press is made once: when the game stays on the page the button is his", async () => {
    const w = await world(state("a", gate(1))).ready();
    w.pass(4600);
    assert.equal(w.text(), "Joining Practice 1");
    w.pass(60000);
    assert.equal(w.events.length, 1);
    assert.equal(w.kids()[1].nodeName, "Buttons");
    w.stop();
});

test("every session of both kinds of weekend, each followed anew", async () => {
    const sprint = [0, 1, 17, 14, 15, 16, 13, 12, 5, 6, 7, 8, 9, 10];
    for (const [order, stages] of [[null, [1, 2, 4, 5, 6, 7, 9]], [sprint, [1, 14, 15, 16, 12, 5, 6, 7, 9]]]) {
        const w = await world(state("a"), { order }).ready();
        for (const [i, stage] of stages.entries()) {
            w.next(stage);
            w.go("SessionOptions");
            w.set(state("a", i ? { session: { session_type: stages[i - 1] } } : {}, {}, word("manage", stages[i - 1] || 1, i + 1)));
            if (i) {
                assert.match(w.text(), /^Waiting for Jo to start /, "the last session's choice says nothing about this one");
                w.pass(2000);
            }
            assert.equal(w.events.length, i ? i : 0);
            w.set(state("a", runs(stage)));
            w.pass(800);
            assert.equal(w.events.length, i + 1, "stage " + stage);
            w.go("PreSession");
        }
        w.stop();
    }
});

test("a guest who is behind waits for the host's career, and may simulate only when an old room never brings it", async () => {
    const live = { not_live: "the host is in Qualifying 1", not_live_kind: "behind" };
    const w = await world(state("a", { stage: 5 }, live)).ready();
    assert.equal(w.text(), "Jo is in Qualifying 1");
    w.pass(600000);
    assert.equal(w.text(), "Jo is in Qualifying 1", "between two sessions the host's career still comes");
    w.set(state("a", runs(5), { not_live: "it opens", not_live_kind: "importing" }));
    w.pass(120000);
    assert.equal(w.text(), "Loading Jo's career");
    w.set(state("a", runs(5), live));
    w.pass(61000);
    assert.equal(w.text(), null);
    assert.equal(w.band.up, false, "the room's line says what to do");
    assert.deepEqual(w.events, []);
    w.stop();
});

test("while the host's career is still to come the guest isn't sent into the set-up, unless the room waits for him", () => {
    const { model } = world(state("a"));
    const see = (s) => model.scene(model.pickState(s), { view: "RaceWeekend", screen: "SessionOptions", stage: 2, order: null, silent: false });
    for (const kind of ["practice", "grid"]) {
        const live = { not_live: "opens soon", not_live_kind: kind };
        assert.equal(see(state("a", {}, live, word("manage", 2))).enter, null);
        assert.equal(see(state("a", gate(2), live)).enter, "start");
    }
});

test("the page is the game's own for the host, without a room, and where this game can't follow", () => {
    const { model } = world(state("a"));
    const see = (s, ctx) => model.scene(model.pickState(s), { view: "RaceWeekend", screen: "SessionOptions", stage: 1, order: null, silent: false, ...ctx });
    assert.ok(see(state("a")));
    assert.equal(see(state("h")), null);
    assert.equal(see({ room: null }), null);
    assert.equal(see(state("a"), { silent: true }), null);
    assert.equal(see(state("a"), { screen: "PreSession" }), null);
    assert.equal(see(state("a", {}, {}, { link: { state: "closed" } })), null);
    for (const kind of ["live_off", "version", "launcher", "own_weekend", null])
        assert.equal(see(state("a", {}, { not_live: "x", not_live_kind: kind })), null, String(kind));
    assert.equal(see(state("a", {}, { members: [JO, { ...ARI, live: { missing: ["race.puppet"] } }] })), null);
    assert.equal(see(state("a", {}, { host_left: true })).text, "Waiting for Jo to come back");
    assert.equal(see(state("a", {}, { host_left: true }, { notices: [{ kind: "host", text: "Continue works for you alone" }] })), null);
    assert.ok(see(state("a", gate(1), { members: [JO, { ...ARI, spectator: true }] })).enter, "one who only watches goes along");
    assert.ok(see(state("a", gate(1), {}, { link: { state: "connecting" } })).enter, "a short reconnect changes nothing");
});

test("no word on the page tells a guest to choose, press or simulate", () => {
    const { model } = world(state("a"));
    const all = [state("a"), state("a", gate(1)), state("a", runs(5)), state("a", {}, {}, word("simulate")), state("a", {}, { host_left: true })];
    for (const s of all)
        assert.doesNotMatch(model.scene(model.pickState(s), { view: "RaceWeekend", screen: "SessionOptions", stage: 1, order: null }).text, /choose|press|simulate\b|undefined|null/i);
});

test("the host's page is left alone and tells its choice, again only to somebody new", async () => {
    const w = await world(state("h")).ready();
    assert.equal(w.kids()[1].nodeName, "Buttons");
    assert.equal(w.kids()[1].attributes.canSimulate, true);
    w.go("PreSession");
    w.go("Warehouse");
    w.go("PreSession");
    w.go("SessionOptions");
    w.go("SimulatingSessions");
    assert.deepEqual(w.sent.map((t) => t.body.weekend.choice), [null, "manage", null, "simulate"]);
    assert.ok(w.sent.every((t) => t.topic === FIA && t.body.text && t.body.weekend.stage === 1));
    w.time += 5;
    w.go("PreSession");
    w.set(state("h", {}, { members: [JO, ARI, BO] }));
    const [a, b] = w.sent.slice(-2).map((t) => t.body.weekend);
    assert.deepEqual(a, b, "the same choice under the same number");
    w.go("Race");
    assert.equal(w.sent.at(-1).body.weekend.choice, null, "nothing is left over for the next weekend");
    assert.deepEqual(w.events, []);
    w.stop();
});

test("a guest who comes back, or is in a room opened again, hears the host's choice again under its old number", async () => {
    const alone = { members: [JO, { ...ARI, connected: false }] };
    const reopened = { room: { code: "XYZ" } };
    for (const [away, back, why] of [
        [state("h", {}, alone), state("h", {}), "the guest's launcher started again"],
        [{ room: null, live: null }, state("h", {}, {}, reopened), "the room opened again with the guest in it at once"],
        [state("h", {}, { members: [JO] }, reopened), state("h", {}, {}, reopened), "the room opened again and the guest came"],
    ]) {
        const w = await world(state("h", {}), { screen: "PreSession" }).ready();
        assert.equal(w.sent.length, 1);
        w.set(away);
        await settle();
        w.set(back);
        await settle();
        assert.equal(w.sent.length, 2, why);
        assert.deepEqual(w.sent[1].body.weekend, w.sent[0].body.weekend, why);
        w.set(back);
        await settle();
        assert.equal(w.sent.length, 2, "once each");
        w.stop();
    }
});

test("a word the room didn't take is said again, and nobody is told when the host is alone", async () => {
    const w = await world(state("h"), { screen: "PreSession" }).ready();
    w.accept = false;
    w.go("Race");
    await settle();
    w.accept = true;
    w.pass(3000);
    await settle();
    assert.equal(w.sent.length, 3);
    w.stop();
    const alone = await world(state("h", {}, { members: [JO, { ...ARI, connected: false }] }), { screen: "PreSession" }).ready();
    assert.deepEqual(alone.sent, []);
});

const starts = (w) => w.events.filter((e) => e[0] === "start");

test("the host's session already runs: the set-up page counts down in its start button and presses it, once", async () => {
    const w = await world(state("a", runs(1)), { screen: "PreSession" }).ready();
    assert.equal(w.label(), "Joining in 10");
    assert.equal(w.stopButton().label, "Change set-up");
    w.pass(4000);
    assert.equal(w.label(), "Joining in 6");
    assert.deepEqual(starts(w), []);
    w.pass(6000);
    assert.equal(starts(w).length, 1);
    w.pass(600000);
    assert.equal(starts(w).length, 1, "a start that doesn't come through is his to press again");
    assert.equal(w.label(), "Join it now, it already runs");
    assert.equal(w.stopButton(), null);
    w.stop();
    assert.deepEqual(w.open(), [0, null, null, 0]);
});

test("before the session runs the start is his: no countdown, with the start open or not", async () => {
    for (const s of [state("a"), state("a", gate(1)), state("a", {}, {}, word("manage")), state("a", { session: { session_type: 1 } })]) {
        const w = await world(s, { screen: "PreSession" }).ready();
        w.pass(600000);
        assert.deepEqual(w.events, []);
        assert.equal(w.stopButton(), null);
        w.stop();
    }
});

test("Change set-up, the set-up itself and a list of the page each stop it for this session", async () => {
    for (const [name, halt] of [["the button", (w) => w.stopButton().onSelect()], ["the set-up", (w) => { w.go("Warehouse"); w.go("PreSession"); }], ["back", (w) => { w.go("SessionOverview"); w.go("PreSession"); }]]) {
        const w = await world(state("a", runs(1)), { screen: "PreSession" }).ready();
        w.pass(3000);
        halt(w);
        await settle();
        w.pass(600000);
        assert.deepEqual(starts(w), [], name);
        assert.equal(w.label(), "Join it now, it already runs", name);
        w.set(state("a"));
        w.next(2);
        w.set(state("a", runs(2)));
        w.pass(10000);
        assert.equal(starts(w).length, 1, "the next session is a new one");
        w.stop();
    }
});

test("nothing starts while something is missing, and it goes on once that is there", async () => {
    const lacks = { "Parts.missingPartsCar2": true, "Parts.powertrainPartViolatesPenaltyCar1": true, "RaceSim.PlayerCar2.driverIndex": -1, "DriverData.6.driverInjured": true,
        "Weekend.TyreSets.5.activeTyreSet": undefined, "RaceSim.PlayerCar1.index": undefined };
    for (const [k, v] of Object.entries(lacks)) {
        const w = await world(state("a"), { screen: "PreSession" }).ready();
        w.data[k] = v;
        w.set(state("a", runs(1)));
        w.pass(60000);
        assert.deepEqual(w.events, [], k);
        w.data[k] = COMPLETE[k];
        w.pass(5000);
        w.data[k] = v;
        w.pass(60000);
        assert.deepEqual(w.events, [], k + " went during the countdown");
        w.data[k] = COMPLETE[k];
        w.pass(12000);
        assert.equal(starts(w).length, 1, k);
        w.stop();
    }
    const w = await world(state("a", runs(1)), { screen: "PreSession" }).ready();
    w.gate.needs = () => [{ part: "front_wing" }];
    w.pass(60000);
    assert.deepEqual(w.events, []);
    w.gate.needs = () => [];
    w.page.state.disableContinueButton = true;
    w.pass(60000);
    assert.deepEqual(w.events, [], "a tutorial blocks the page's own button");
    w.stop();
});

test("the race wants a strategy with a first tyre; a knockout session only the car that is left", () => {
    const { model } = world(state("a"));
    const ask = (stage, change) => { const d = { ...COMPLETE, ...change }; return model.complete({ get: (c, k, or) => d[[...c, k].join(".")] ?? or }, stage); };
    for (const stage of [1, 5, 9, 12])
        assert.equal(ask(stage, {}), true);
    for (const stage of [9, 12]) {
        assert.equal(ask(stage, { "RaceSim.CarStrategies.4.currentSelectedStrategy": undefined }), false);
        assert.equal(ask(stage, { "RaceSim.CarStrategies.5.5.Current.Stints.0.tyreType": -1 }), false);
    }
    const out = { "Weekend.TyreSets.4.activeTyreSet": undefined };
    assert.deepEqual([5, 6, 7, 15, 16].map((stage) => ask(stage, out)), [false, true, true, true, true]);
    assert.equal(ask(6, { ...out, "Weekend.TyreSets.5.activeTyreSet": undefined }), false);
    assert.equal(ask(6, { ...out, "Parts.missingPartsCar1": true }), false);
});

test("the countdown ends without a start when the room can't be joined any more", async () => {
    const stops = [state("a", runs(1), { host_left: true }), state("a", runs(1), {}, { link: { state: "down" } }), state("a"), state("a", runs(1), { not_live: "loading", not_live_kind: "importing" }),
        state("a", { ...runs(1), frames_stale: true }), state("a", runs(1), { paused: { member: "h", name: "Jo" } }), { room: null }];
    for (const s of stops) {
        const w = await world(state("a", runs(1)), { screen: "PreSession" }).ready();
        w.pass(5000);
        w.set(s);
        w.pass(60000);
        assert.deepEqual(w.events, [], JSON.stringify(s).slice(0, 200));
        w.stop();
    }
    const w = await world(state("a", runs(1)), { screen: "PreSession" }).ready();
    w.gate.held = false;
    w.pass(60000);
    assert.deepEqual(w.events, [], "without the hold his own session would start");
    w.stop();
});

test("his own press isn't made a second time while the game takes it", async () => {
    const w = await world(state("a", gate(1)), { screen: "PreSession" }).ready();
    w.press();
    w.gate.kept = false;
    w.set(state("a"));
    w.set(state("a", runs(1)));
    w.pass(60000);
    assert.deepEqual(w.events, []);
    w.stop();
});

test("the host is never counted down", async () => {
    const w = await world(state("h", runs(1)), { screen: "PreSession" }).ready();
    w.pass(60000);
    assert.deepEqual(w.events, []);
    w.stop();
});

test("an open question, menu or list of the game stops the countdown; its tutorial does only while it speaks, its toasts never", async () => {
    for (const quiet of [{ p: 9 }, { p: 12 }]) {
        const w = await world(state("a"), { screen: "PreSession" }).ready();
        w.layers = [quiet];
        w.set(state("a", runs(1)));
        w.pass(10000);
        assert.equal(starts(w).length, 1, JSON.stringify(quiet));
        w.stop();
    }
    for (const open of [{ p: 0 }, { p: 5 }, { p: 10 }, { p: 16 }, { p: 9, says: true }]) {
        const w = await world(state("a", runs(1)), { screen: "PreSession" }).ready();
        w.pass(5000);
        w.layers = [open];
        w.pass(5000);
        w.layers = [];
        w.pass(60000);
        assert.deepEqual(starts(w), [], JSON.stringify(open));
        w.stop();
    }
});

test("the set-up page is asked for under the name the game loads it by, or a second copy is wrapped that nobody sees", () => {
    for (const file of ["options.js", "waiting.js"]) {
        const ids = [...fs.readFileSync(path.join(mp, file), "utf8").matchAll(/"(project\/[^"]*presessionview)"/gi)].map((m) => m[1]);
        assert.deepEqual([...new Set(ids)], ["project/modules/raceWeekend/PreSessionView"], file);
    }
});

test("a short gap in the room starts no new countdown for the session he wants to start himself", async () => {
    const gaps = {
        "no live word": (w) => w.set(state("a", null, {}, { live: null })),
        "no session named yet": (w) => w.set(state("a")),
        "the link is down": (w) => w.set(state("a", runs(1), {}, { link: { state: "down" } })),
        "the room is gone and back": (w) => { w.set({ room: null, live: null, link: null, topics: [], notices: [] }); return w.again(); },
    };
    for (const [name, gap] of Object.entries(gaps)) {
        const w = await world(state("a", runs(1)), { screen: "PreSession" }).ready();
        w.pass(3000);
        w.stopButton().onSelect();
        await gap(w);
        await settle();
        w.pass(5000);
        w.set(state("a", runs(1)));
        await settle();
        w.pass(60000);
        assert.deepEqual(starts(w), [], name);
        w.next(2);
        w.set(state("a", runs(2)));
        w.pass(10000);
        assert.equal(starts(w).length, 1, name + ": the next session is a new one");
        w.stop();
    }
});

test("another room, or the same session asked for anew by its host, counts down again", async () => {
    for (const change of [(w) => w.set(state("a", gate(1))), (w) => w.set(state("a", null, {}, { room: { code: "XYZ" }, live: null }))]) {
        const w = await world(state("a", runs(1)), { screen: "PreSession" }).ready();
        w.stopButton().onSelect();
        change(w);
        w.set(state("a", runs(1), {}, { room: { code: w.now.room.code } }));
        w.pass(10000);
        assert.equal(starts(w).length, 1);
        w.stop();
    }
});

const choice = (by, more) => ({ chooses: true, choice: { id: 3, stage: 1, to: null, by, asked: ["h", "a"], decided: null, go: false, ...more } });
const buttons = (w) => { const b = w.kids()[1]; return b.attributes.className === "f1m-options" ? b.children.slice(1).map((c) => c.children[0].attributes) : null; };

test("the host's simulate asks the room first, waits for the others, and starts once they agree", async () => {
    const w = await world(state("h", { chooses: true })).ready();
    w.page.onConfirmQuickSim(false);
    assert.deepEqual(w.events, [["quick", false]], "closing the question is the game's");
    w.page.onConfirmQuickSim(true);
    await settle();
    assert.deepEqual([w.events.length, w.votes], [1, [{ choice: "simulate", to: null, alone: false }]]);
    w.set(state("h", choice({ h: "simulate" })));
    assert.equal(w.text(), "Simulate Practice 1, 1 of 2. Waiting for Ari");
    const [alone, again] = buttons(w);
    assert.deepEqual([alone.label, again.label], ["Simulate without waiting", "Choose again"]);
    again.onSelect();
    alone.onSelect();
    await settle();
    assert.deepEqual(w.votes.slice(1), [{ choice: null, to: null, alone: false }, { choice: "simulate", to: null, alone: true }]);
    const go = state("h", choice({ h: "simulate", a: "simulate" }, { decided: "simulate", go: true }));
    w.set(go);
    w.set(go);
    assert.deepEqual(w.events.slice(1), [["quick", true]], "the game's own press, once");
    w.stop();
});

test("each way to simulate comes back as the one the host chose", async () => {
    for (const [how, event, to] of [["onConfirmSimEvent", "event", 5], ["onConfirmSimToRace", "race", 9]]) {
        const w = await world(state("h", { chooses: true })).ready();
        w.page[how](true);
        await settle();
        assert.equal(w.votes[0].to, to);
        w.set(state("h", choice({ h: "simulate" }, { id: how, to, decided: "simulate", go: true })));
        assert.deepEqual(w.events, [[event, true]]);
        w.stop();
    }
    const { model } = world(state("h"));
    assert.equal(model.reaches("onConfirmSimToRace", 1, [0, 1, 14, 15, 16, 12, 5, 6, 7, 9], 14), 12, "a sprint comes before the race");
});

test("without a vote in the room, without company, or refused by it, simulate is the game's own at once", async () => {
    for (const s of [state("h", {}), state("h", { chooses: true }, { members: [JO] }), state("h", { chooses: false })]) {
        const w = await world(s).ready();
        w.page.onConfirmQuickSim(true);
        assert.deepEqual([w.events, w.votes], [[["quick", true]], []]);
        w.stop();
    }
    const w = await world(state("h", { chooses: true })).ready();
    w.accept = false;
    w.page.onConfirmQuickSim(true);
    await settle();
    assert.deepEqual(w.events, [["quick", true]]);
    w.stop();
});

test("a guest on the page reads what the host does there, and agrees with one button", async () => {
    const w = await world(state("a", { chooses: true }, { members: [{ ...JO, step: "options" }, ARI] })).ready();
    assert.equal(w.text(), "Jo is choosing: manage or simulate Practice 1");
    w.set(state("a", choice({ h: "simulate" }, { to: 9 })));
    assert.equal(w.text(), "Jo wants to simulate up to the race");
    const [b] = buttons(w);
    assert.equal(b.label, "Simulate too, 1 of 2");
    b.onSelect();
    assert.deepEqual(w.votes, [{ choice: "simulate", to: 9, alone: false }]);
    w.set(state("a", { follow: { from: 1, to: null, by: "h", step: "host" } }));
    assert.equal(w.text(), "Waiting for Jo. The career comes by itself");
    w.set(state("a", { follow: { from: 1, to: 9, by: "h", step: "loading" } }));
    assert.equal(w.text(), "Loading Jo's career");
    assert.deepEqual(w.events, []);
    w.stop();
});
