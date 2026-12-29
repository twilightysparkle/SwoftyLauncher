import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";
import { nativeModule } from "./native-module.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer/mp");
const source = fs.readFileSync(path.join(root, "orders.js"), "utf8");
const css = fs.readFileSync(path.join(root, "orders.css"), "utf8");
const plain = (x) => JSON.parse(JSON.stringify(x));

let now = 0;

function load(kit, motion, native) {
    let factory = null;
    class Clock extends Date { static now() { return now; } }
    vm.runInNewContext(source, { define: (_deps, f) => { factory = f; }, Date: Clock, Promise });
    return factory(kit || {}, motion || {}, native || {});
}

const { model } = load();

function game(over) {
    const g = { is: { tyreWearStrategy: 2, pitStopState: 0 }, second: 100, paused: null, told: [], now: 0, ...over };
    g.t = model.createTracker({
        read: (car, prop) => g.is[prop],
        clock: () => g.second,
        paused: () => g.paused,
        fixed: () => !!g.fixed,
        changed: (list) => g.told.push(...list.map((o) => o.state)),
    });
    g.t.value(4, "pace", g.is.tyreWearStrategy, 0);
    g.press = (command, args, car = 4) => g.t.press({ car, command, args, at: g.now }, g.now);
    g.run = (ms, step = 250, rate = 1) => {
        for (let at = 0; at < ms; at += step) {
            g.now += step;
            g.second += (step / 1000) * rate;
            g.t.tick(g.now);
        }
    };
    g.stand = (ms) => g.run(ms, 250, 0);
    g.state = (car = 4) => { const o = g.t.view(car); return o ? o.state : null; };
    return g;
}

test("a mode is only confirmed after the host had time to put it back", () => {
    const g = game();
    g.press("pace", { value: 0 });
    g.is.tyreWearStrategy = 0;
    assert.equal(g.state(), "sent", "shown at once");
    g.run(4000);
    assert.equal(g.state(), "sent", "the core still waits for the host's value");
    g.run(1500);
    assert.equal(g.state(), "taken");
    assert.equal(model.lineOf(g.t.view(4), {}).word, "done");
    g.run(4000);
    assert.equal(g.state(), null);
    assert.equal(g.t.busy(), false, "nothing is left to tick for");
});

test("a mode the host's game puts back is not taken, and names the old one", () => {
    const g = game();
    g.press("pace", { value: 0 });
    g.is.tyreWearStrategy = 0;
    g.run(3000);
    g.is.tyreWearStrategy = 2;
    g.run(2000);
    assert.equal(g.state(), "returned");
    const line = model.lineOf(g.t.view(4), { host: "Ari", label: (_g, v) => ["Attack", "Aggressive", "Standard"][v] });
    assert.equal(line.word, "refused");
    assert.equal(line.reason, "Stays on Standard");
});

test("at high speed a value that goes away and comes back was taken", () => {
    const g = game();
    g.press("pace", { value: 0 });
    g.is.tyreWearStrategy = 0;
    g.run(250, 250, 16);
    g.is.tyreWearStrategy = 2;
    g.run(500, 250, 16);
    assert.equal(g.state(), "sent", "not called lost yet");
    g.is.tyreWearStrategy = 0;
    g.run(250, 250, 16);
    assert.equal(g.state(), "taken");
});

test("a host that stands still holds the order, for as long as it takes", () => {
    const g = game();
    g.press("pace", { value: 0 });
    g.is.tyreWearStrategy = 0;
    g.stand(60000);
    assert.equal(g.state(), "waiting");
    assert.equal(model.lineOf(g.t.view(4), { host: "Ari", paused: null }).word, "waiting", "no claim about a pause nobody reported");
    assert.equal(model.lineOf(g.t.view(4), { host: "Ari", paused: true }).word, "host paused");
    g.run(6000);
    assert.equal(g.state(), "taken");
});

test("a pause the room reports shows at once", () => {
    const g = game({ paused: true });
    g.press("pit_request", { tyre: 3 });
    assert.equal(g.state(), "waiting");
    assert.equal(model.lineOf(g.t.view(4), { paused: true }).word, "host paused");
});

test("a refusal gives the reason in plain words and drops the pressed value", () => {
    const g = game();
    g.press("pace", { value: 0 });
    g.is.tyreWearStrategy = 0;
    g.t.notice({ id: 1, kind: "order_refused", text: "The host's game refused your pace order: that session is over" }, 100);
    const o = g.t.view(4);
    assert.equal(o.state, "refused");
    assert.equal(o.why, "Session is over");
    assert.equal(model.chosen(o, 0), 2, "the old value is marked although the game still holds the new one");
    assert.equal(model.chosen(o, 2), 2);
});

test("a refusal without a car is not pinned on one of two cars", () => {
    const g = game();
    g.press("pit_request", {}, 4);
    g.press("pit_request", {}, 5);
    const text = (why) => ({ kind: "order_refused", text: "The host's game refused your pit_request order: " + why });
    g.t.notice(text("the car is retiring"), 10);
    assert.equal(model.lineOf(g.t.view(4), {}).word, "maybe refused");
    assert.equal(model.lineOf(g.t.view(5), {}).word, "maybe refused");
    g.press("pit_request", {}, 4);
    g.press("pit_request", {}, 5);
    g.t.notice(text("car 5 is not in this session (4 cars)"), 20);
    assert.equal(g.state(4), "sent");
    assert.equal(model.lineOf(g.t.view(5), {}).reason, "Car not in session");
});

test("a car sent out is confirmed when it leaves the garage, and else has no answer", () => {
    const g = game();
    g.is.pitStopState = 6;
    g.press("pit_release", { value: true });
    g.run(10000);
    assert.equal(g.state(), "sent");
    g.is.pitStopState = 5;
    g.run(250);
    assert.equal(g.state(), "taken");
    g.is.pitStopState = 6;
    g.press("pit_release", { value: true });
    g.run(16000);
    assert.equal(g.state(), "noanswer");
});

test("an order nothing comes back for never says the car has it", () => {
    const g = game();
    g.press("setup_submit", {});
    g.run(9000);
    assert.equal(g.state(), "unconfirmed");
    assert.equal(model.lineOf(g.t.view(4), {}).word, "sent");
    assert.ok(!g.told.includes("taken"));
});

test("a value this screen cannot read is not called taken or lost", () => {
    const g = game();
    g.press("kerbs", { value: true });
    g.run(9000);
    assert.equal(g.state(), "unconfirmed");
});

test("the close of the set-up screen does not replace the set-up just confirmed", () => {
    const g = game();
    g.press("setup_preview", { values: [{}] });
    assert.equal(g.state(), null, "choices on the way are not shown");
    g.press("setup_submit", {});
    g.press("setup_cancel", {});
    assert.equal(g.t.view(4).command, "setup_submit");
    g.t.notice({ kind: "order_refused", text: "The host's game refused your car_setup order: the car's last set-up is still being fitted" }, 5);
    assert.equal(g.t.view(4).why, "Set-up being fitted");
});

test("a set-up that can't change in this session is refused at once", () => {
    const g = game({ fixed: true });
    g.press("setup_submit", {});
    assert.equal(g.state(), "refused");
    assert.equal(g.t.view(4).why, "Both need 1.13.25");
    g.press("pit_release", { value: true });
    assert.equal(g.t.order(4, "out").state, "sent", "a car can still be sent out");
});

test("a failed order stays in view over a newer one on its way", () => {
    const g = game();
    g.press("pit_request", {});
    g.t.notice({ kind: "order_refused", text: "The host's game refused your pit_request order: the car is retiring" }, 5);
    g.press("pace", { value: 1 });
    assert.equal(g.t.view(4).command, "pit_request");
});

test("orders end with the host's leaving, and new ones say so at once", () => {
    const g = game();
    g.press("pace", { value: 0 });
    g.t.hostGone(true, 1);
    assert.equal(g.state(), "lost");
    g.press("pit_request", {});
    assert.equal(g.t.view(4).state, "lost");
});

test("the room's own answers, once it sends them, settle an order by its press", () => {
    const g = game();
    g.now = 1000;
    g.press("setup_submit", {});
    g.t.answers([{ car: 4, command: "setup_submit", pressed_at: 999, state: "ok" }], 1100);
    assert.equal(g.state(), "sent", "an older press is not this one");
    g.t.answers([{ car: 4, command: "setup_submit", pressed_at: 1000, state: "ok" }], 1200);
    assert.equal(g.state(), "taken");
    g.now = 2000;
    g.press("pace", { value: 0 });
    g.t.answers([{ car: 4, command: "pace", pressed_at: 2000, state: "refused", reason: "the session has not started" }], 2100);
    assert.equal(g.t.view(4).why, "Session not started");
});

test("the confirm of a set-up is known by its press, whatever the core calls it", () => {
    // core_test.cpp's order_events sends the same press out as a car_setup.
    const g = game();
    const at = 1766450000123;
    g.t.press({ car: 4, command: "setup_submit", args: {}, at }, 0);
    g.t.answers([{ car: 4, command: "car_setup", pressed_at: null, state: "ok" }], 100);
    assert.equal(g.state(), "sent", "an answer without the press is nobody's");
    g.t.answers([{ car: 4, command: "car_setup", pressed_at: at, state: "ok" }], 200);
    assert.equal(model.lineOf(g.t.view(4), {}).word, "done");
});

test("what failed after the car had its set-up stands behind done", () => {
    const g = game();
    g.t.press({ car: 4, command: "setup_submit", args: {}, at: 7 }, 0);
    const note = "the set-up is on the car, but the game's check for a pit lane start failed; the set-up is on the car, but the game did not take its run plan";
    g.t.answers([{ car: 4, command: "car_setup", pressed_at: 7, state: "ok", note }], 100);
    const line = model.lineOf(g.t.view(4), {});
    assert.deepEqual([line.word, line.reason], ["done", "Pit start not checked, Run plan not taken"]);
});

test("parts that parc ferme keeps stand behind done", () => {
    const g = game();
    g.t.press({ car: 4, command: "setup_submit", args: {}, at: 7 }, 0);
    const note = "only the fuel, tyres and front wing changed: this version of the game can't check a car that breaks parc ferme";
    g.t.answers([{ car: 4, command: "car_setup", pressed_at: 7, state: "ok", note }], 100);
    const line = model.lineOf(g.t.view(4), {});
    assert.deepEqual([line.word, line.reason], ["done", "Locked parts not taken"]);
});

test("the room's answer corrects a refusal that named no car", () => {
    const g = game();
    for (const car of [4, 5])
        g.t.press({ car, command: "setup_submit", args: {}, at: 100 + car }, 0);
    g.t.notice({ kind: "order_refused", text: "The host's game refused your car_setup order: the car is not in its garage" }, 10);
    assert.equal(model.lineOf(g.t.view(4), {}).word, "maybe refused");
    const row = (car, state, reason) => ({ car, command: "car_setup", pressed_at: 100 + car, state, reason });
    g.t.answers([row(4, "ok"), row(5, "refused", "the car is not in its garage")], 20);
    assert.equal(model.lineOf(g.t.view(4), {}).word, "done");
    assert.deepEqual([model.lineOf(g.t.view(5), {}).word, model.lineOf(g.t.view(5), {}).reason], ["refused", "Must be in its garage"]);
    g.t.answers([row(5, "ok")], 30);
    assert.equal(model.lineOf(g.t.view(5), {}).word, "refused", "a sure one stays");
});

test("a refusal that names its car leaves the other one alone", () => {
    const g = game();
    for (const car of [4, 5])
        g.t.press({ car, command: "setup_submit", args: {}, at: 100 + car }, 0);
    g.t.notice({ kind: "order_refused", text: "The host's game refused your car_setup order: car 5: the car is not in its garage" }, 10);
    assert.equal(g.state(4), "sent");
    assert.equal(model.lineOf(g.t.view(5), {}).word, "refused");
});

test("parc ferme holds a guest's car from its first run on, through the game's own dialog", () => {
    const at = (kind, stageName) => ({ kind, stageName });
    assert.equal(model.locked(at("practice", "P1"), true), false);
    assert.equal(model.locked(at("qualifying", "Q1"), false), false);
    assert.equal(model.locked(at("qualifying", "Q1"), true), true);
    assert.equal(model.locked(at("qualifying", "Q2"), false), true);
    assert.equal(model.locked(at("sprint-qualifying", "SQ1"), true), true);
    assert.equal(model.locked(at("race", "Race"), true), false);
    const rows = node("CarSetupSetupContent", { canEditFullCarSetup: true, onBreakParcFerme() { } });
    const stock = node("div", {}, node("Portal", {}), node("ButtonDropDown", {}, rows));
    const drawn = model.lockRows(stock);
    assert.equal(drawn.children[1].children[0].attributes.canEditFullCarSetup, false);
    assert.equal(rows.attributes.canEditFullCarSetup, true, "the game's own is not touched");
    assert.equal(drawn.children[0], stock.children[0]);
    const other = node("div", {}, node("Portal", {}));
    assert.equal(model.lockRows(other), other);
});

test("an unknown reason and orders that stay in the player's own game", () => {
    assert.equal(model.plainReason("0x2233430 faulted"), "Host's game said no");
    for (const why of ["another player's car can't be set up during a session yet", "this game version can't set up another player's car during a session",
        "You can't change the set-up during a session yet. Set the car up before the session starts.",
        "Changing the set-up during a session is switched off right now. Set the car up before the session starts."])
        assert.equal(model.plainReason(why), "Set-up is locked now");
    assert.equal(model.plainReason("the car is not in its garage"), "Must be in its garage");
    assert.equal(model.plainReason("car 1: There isn't enough fuel left for another run. Set the car up first, with fuel for the run."), "Add fuel in set-up");
    assert.equal(model.plainReason("car 1: There isn't enough fuel left for another run. Your car can't be refuelled during a session yet."), "Not enough fuel");
    assert.equal(model.plainReason("car 2: These tyres are already on the car. Pick another set."), "Already on this set");
    const g = game();
    for (const c of ["strategy", "pause", "playback_rate", "radio", "constructor"])
        assert.equal(g.press(c, { value: 1 }), null);
    assert.equal(g.press("delay_pit", { value: false }), null, "the pit screen sends it with every stop");
});

test("only a guest in a running session has orders to follow", () => {
    const live = { me: "b", race: { session: "Race" }, members: [{ id: "a", host: true }, { id: "b" }] };
    assert.equal(model.guestIn(live), true);
    assert.equal(model.guestIn({ ...live, me: "a" }), false);
    assert.equal(model.guestIn({ ...live, race: { session: null } }), false);
    assert.equal(model.guestIn({ ...live, not_live: "x" }), false);
    assert.equal(model.guestIn({ ...live, members: [{ id: "b", spectator: true }] }), false);
    assert.equal(model.guestIn(null), false);
});

test("a guest between two sessions sets its cars up for the next one", () => {
    const live = (over, me) => ({ me: "b", race: {}, members: [{ id: "a", host: true }, { id: "b", ...me }], ...over });
    assert.equal(model.guestBefore(live()), true);
    assert.equal(model.guestBefore(live({ race: { session: "Race" } })), false);
    assert.equal(model.guestBefore(live({ race: null })), false);
    assert.equal(model.guestBefore(live({ not_live: true })), false);
    assert.equal(model.guestBefore(live({ me: "a" })), false);
    assert.equal(model.guestBefore(live({}, { spectator: true })), false);
    assert.equal(model.guestBefore(null), false);
});

test("before the start a car's line says what the room says of its orders", () => {
    const list = [
        { id: 1, car: 4, command: "pace", state: "ok", reason: "" },
        { id: 2, car: 4, command: "car_setup", state: "replaced", reason: "a later order took its place" },
        { id: 3, car: 4, command: "car_setup", state: "sent", reason: "" },
        { id: 4, car: 5, command: "ers", state: "refused", reason: "car 5: the session has not started" },
        { id: 5, car: 4, command: "unknown", state: "sent", reason: "" },
    ];
    const line = (car, from = 0, away = false) => {
        const l = model.lineOf(model.beforeStart(list, from, car, away), { host: "Ari" });
        return l && [l.title, l.word, l.tone, l.reason || ""];
    };
    assert.deepEqual(line(4), ["Set-up", "sent", "waiting", ""]);
    assert.deepEqual(line(5), ["ERS", "refused", "lost", "Session not started"]);
    assert.equal(line(6), null);
    assert.equal(line(5, 4), null, "one of the session before");
    assert.deepEqual(line(4, 0, true), ["Set-up", "not sent", "lost", "Ari is away"]);
    list[2].state = "ok";
    assert.deepEqual(line(4), ["Set-up", "done", "ready", ""]);
    list.push({ id: 6, car: 4, command: "car_setup", state: "refused", reason: "the session had already started" });
    list.push({ id: 7, car: 4, command: "pace", state: "sent", reason: "" });
    assert.deepEqual(line(4), ["Set-up", "refused", "lost", "Session has started"], "a failure stays in view");
    list.push({ id: 8, car: 4, command: "car_setup", state: "sent", reason: "" });
    assert.deepEqual(line(4), ["Set-up", "sent", "waiting", ""], "until a later one of its kind");
    assert.equal(model.beforeStart(undefined, 0, 4, false), null);
});

test("an order from before the start is followed by the room's answer alone", () => {
    const g = game();
    g.t.adopt({ car: 4, command: "pace", pressed_at: null, state: "sent" }, g.now);
    g.run(2000);
    assert.equal(g.state(), "sent", "the car's own value says nothing of it");
    g.t.answers([{ car: 4, command: "pace", pressed_at: null, state: "ok" }], g.now);
    assert.equal(g.state(), "taken");
    g.t.adopt({ car: 5, command: "car_setup", pressed_at: 7, state: "refused", reason: "the session had already started" }, g.now);
    assert.equal(g.state(5), "refused", "one too late for the start is not lost in silence");
});

test("a set-up from before the start waits for the host's answer, whatever this session allows", () => {
    for (const command of ["setup_submit", "car_setup"]) {
        const g = game({ fixed: true });
        const at = g.now;
        g.t.adopt({ car: 4, command, pressed_at: 7, state: "sent", reason: "" }, at);
        assert.equal(g.t.order(4, "setup").state, "sent", command);
        assert.equal(g.t.order(4, "setup").why, null, command);
        g.run(1000);
        assert.equal(g.t.order(4, "setup").state, "sent", command);
        g.t.answers([{ car: 4, command, pressed_at: 7, state: "ok" }], g.now);
        assert.equal(g.t.order(4, "setup").state, "taken", command);
        g.t.adopt({ car: 5, command, pressed_at: 8, state: "sent", reason: "" }, g.now);
        g.t.answers([{ car: 5, command, pressed_at: 8, state: "refused", reason: "the session had already started" }], g.now);
        assert.equal(g.state(5), "refused", command);
        assert.equal(g.t.view(5).why, "Session has started", command);
    }
    const g = game({ fixed: true });
    g.press("setup_submit", {});
    assert.equal(g.state(), "refused", "one pressed in the session still is");
});

test("nothing is said without an order, and a call for a stop is not a stop", () => {
    assert.equal(model.lineOf(null, {}), null);
    assert.equal(model.lineOf({ kind: "called", title: "Pit stop", state: "taken" }, {}).word, "called");
});

test("a mode list is changed on a copy, and only its rows", () => {
    const row = { nodeName: "Row", attributes: { value: 0, onSelect() { } }, children: [] };
    const info = { nodeName: "Info", attributes: { value: 0 }, children: [] };
    const tree = { nodeName: "div", attributes: {}, children: [{ nodeName: "Box", attributes: {}, children: [row] }, info, "text"] };
    const out = model.mapRows(tree, "value", () => ({ rootClassName: "x" }));
    assert.equal(out.children[0].children[0].attributes.rootClassName, "x");
    assert.equal(row.attributes.rootClassName, undefined);
    assert.equal(out.children[1], info);
    assert.equal(model.mapRows(tree, "other", () => ({})), tree);
});

test("the stylesheet uses what Gameface draws", () => {
    assert.doesNotMatch(css, /var\([^)]*,/);
    assert.doesNotMatch(css, /display:\s*grid|border-radius|::|infinite/);
});

class Component {
    setState() { }
    enqueueForceUpdate() { this.drawn = this.render(this.props || {}, {}); }
}

function decorated() {
    class _DriverPanel extends Component { render() { return node("div", { className: "DriverPanel_root" }, node("div", { className: "DriverPanel_lowerPanel" }, node("Top"), node("Content"))); } }
    class Store extends _DriverPanel { constructor() { super(); this.render = () => super.render(); } }
    Object.defineProperty(Store, "name", { value: "_DriverPanel (DataStoreComponent)" });
    class Focus extends Component { render() { return node(Store, {}); } }
    Object.defineProperty(Focus, "name", { value: "_DriverPanel (DataStoreComponent) (Focusable)" });
    class Tutorial extends Component { render() { return node(Focus, {}); } }
    Object.defineProperty(Tutorial, "name", { value: "_DriverPanel (DataStoreComponent) (Focusable) (TutorialComponent)" });
    return { _DriverPanel, Focus, Tutorial };
}

function node(nodeName, attributes, ...children) {
    return { nodeName, attributes: attributes || {}, children: children.flat() };
}

test("the wrap reaches the class that draws, past the game's decorators", () => {
    const { _DriverPanel, Focus, Tutorial } = decorated();
    assert.equal(model.drawing(Tutorial), _DriverPanel);
    assert.equal(model.drawing(Focus), _DriverPanel);
    assert.equal(model.drawing(null), null);
});

test("mount follows the room, and leaves nothing behind", async () => {
    now = 1000;
    const open = new Set();
    const handle = (what) => { const x = { what, remove() { open.delete(x); } }; open.add(x); return x; };
    const wraps = {};
    const native = {
        create: (std) => ({
            wrap: (id, name, spec) => { wraps[name] = { ...spec, drawn: 0, redraw() { wraps[name].drawn++; } }; std.game.require(id); return wraps[name]; },
            remove() { open.delete(all); },
        }),
        inside: (v, name, fn) => ({ ...v, children: v.children.map((c) => (c.attributes.className .split(" ")[0] === name ? fn(c) : c)) }),
    };
    const all = { what: "native" };
    const enters = [];
    const read = [];
    const toasts = [];
    const kit = { h: node, toast: (title, o) => toasts.push(o.text), model: { gameText: (t) => { read.push(t); return t; } }, use: () => { const k = handle("kit"); return () => k.remove(); } };
    const mod = load(kit, { enter: (_el, kind) => enters.push(kind), stop() { } }, { ...native, create: (std) => { open.add(all); return native.create(std); } });
    const guest = { room: { code: "A" }, notices: [], live: { me: "b", race: { session: "Race" }, members: [{ id: "a", name: "Ari", host: true, team: 2 }, { id: "b", name: "Bea", team: 3 }] } };
    let state = { ...guest, live: null };
    let watchers = [];
    const store = {
        get: () => state,
        watch: (select, fn) => { const w = { select, fn, last: select(state) }; watchers.push(w); return () => { watchers = watchers.filter((x) => x !== w); }; },
    };
    const set = (next) => { state = next; watchers.slice().forEach((w) => { const v = w.select(state); if (v !== w.last) { w.last = v; w.fn(v); } }); };
    const car = { tyreWearStrategy: 2, pitStopState: 6, driverLastName: "Verstappen" };
    const seen = {};
    let order = null;
    let tick = null;
    const std = {
        h: node, preact: { Component }, screen: { view: "RaceWeekend" },
        race: { session: { kind: "race", raceTime: 10, inSession: true, focusedCar: null } },
        every: (_ms, fn) => { tick = fn; return handle("timer"); },
        native: { on: (_e, fn) => { order = fn; return handle("listener"); } },
        game: {
            require: (id) => Promise.resolve(id.endsWith("Localisation") ? { translate: (x) => x.charAt(0) + x.slice(1) } : {}), peek: () => null,
            data: {
                get: (at, prop, or) => (prop === "index" ? { PlayerCar1: 4, PlayerCar2: 5 }[at[1]] : prop in car ? car[prop] : or),
                watch: (at, p, fn) => { if (at[1] === "PlayerCar1") { seen[p] = fn; fn(p === "pitStopState" ? 6 : 2); } return handle("watch"); },
            },
        },
    };
    const off = mod.mount(std, store);
    assert.equal(Object.keys(wraps).length, 0, "no room, nothing of the game is touched");
    set(guest);
    assert.ok(wraps.DriverPanelTopBar && wraps.PaceOverview);

    const stock = node("div", { className: "DriverPanelTopBar_content" }, node("div", { className: "DriverPanelTopBar_label focused" }, "VERSTAPPEN"), node("div", { className: "DriverPanelTopBar_spacer focused" }), node("DRS", { className: "" }));
    const bar = () => wraps.DriverPanelTopBar.render(stock, { props: { playerCar: 1, driverIndex: 4 } });
    assert.equal(bar().children.length, 3, "nothing is added to the row");
    assert.equal(bar().children[0], stock.children[0], "the name stays");
    const inner = bar().children[1].children;
    const line = new inner[0].nodeName();
    line.props = inner[0].attributes;
    assert.equal(line.props.focused, true);
    line.base = {};
    line.componentDidMount();
    line.enqueueForceUpdate();
    line.componentDidUpdate();
    assert.equal(line.drawn.children[1].children[0], "", "no order, no words");

    order({ car: 4, command: "pace", args: { value: 0 }, at: now });
    car.tyreWearStrategy = 0;
    line.enqueueForceUpdate();
    line.componentDidUpdate();
    assert.deepEqual(enters, ["order-sent"]);
    assert.ok([...open].some((x) => x.what === "timer"));
    const rows = () => wraps.PaceOverview.render(node("div", {}, [0, 2].map((v) => node("Row", { tyreWearStrategy: v, selected: v === 0, onSelect() { } }))),
        { props: { playerCarContext: ["RaceSim", "PlayerCar1"] } }).children.map((r) => plain(r.attributes));
    assert.equal(line.drawn.children[1].children[0], "sent");
    assert.equal(bar().children[0], stock.children[0]);
    assert.ok(rows()[0].selected);

    set({ ...state, notices: [{ id: 9, kind: "order_refused", text: "The host's game refused your pace order: that session is over" }] });
    await Promise.resolve();
    assert.deepEqual(rows().map((r) => r.selected), [false, true], "the list goes back at once");
    assert.equal(bar().children[0].children[0], "Verstappen: Session is over");
    assert.deepEqual(plain(read), ["Session is over"], "kit sees the letters of a reason");
    car.driverCode = "VER";
    assert.equal(bar().children[0].children[0], "VER: Session is over", "the reason stands where the name was, and says whose car");
    assert.ok(wraps.DriverPanelTopBar.drawn >= 2);
    assert.equal(stock.children[0].children[0], "VERSTAPPEN");

    const pit = { base: {}, set: null, setState(s) { this.set = s; } };
    assert.equal(wraps.DriverCommandPit.when({ context: ["RaceSim", "PlayerCar1"] }, pit), true);
    const pressed = [];
    const garage = wraps.DriverCommandPit.render(node("div", {}, ["SendOut", "Reconfigure"].map((outcome) => node("Button", { outcome, onSelect: () => pressed.push(outcome) }))),
        { props: { context: ["RaceSim", "PlayerCar1"] } });
    garage.children.forEach((b) => b.attributes.onSelect());
    assert.deepEqual(pressed, ["SendOut"], "the set-up screen stays shut");
    assert.deepEqual(toasts, ["Both players need launcher 1.13.25 or newer to change the set-up during a session."]);
    assert.equal(bar().children[0].children[0], "VER: Both need 1.13.25");
    const older = state;
    set({ ...state, live: { ...state.live, race: { ...state.live.race, session_setup: false, session_setup_off: true } } });
    garage.children[1].attributes.onSelect();
    assert.deepEqual(toasts.splice(1), ["Changing the set-up during a session is switched off right now. Set the car up before the session starts."]);
    assert.equal(bar().children[0].children[0], "VER: Set-up is locked now");
    assert.deepEqual(pressed, ["SendOut"]);
    set(older);
    const setUp = wraps.PitOptionsCarSetup;
    const options = { pitHelper: { playerCar: 1 } };
    std.race.session = { ...std.race.session, kind: "qualifying", stageName: "Q1" };
    seen.pitStopState(6);
    assert.equal(setUp.when(options), false, "a car that has not run can still change");
    seen.pitStopState(3);
    assert.equal(setUp.when(options), true);
    assert.equal(setUp.when({ pitHelper: { playerCar: 2 } }), false, "each car by itself");
    std.race.session = { ...std.race.session, kind: "race", stageName: "Race" };
    assert.equal(setUp.when(options), false);
    const closed = state;
    set({ ...state, live: { ...state.live, race: { ...state.live.race, session_setup: true } } });
    const buttons = node("div", {}, node("Button", { outcome: "Reconfigure", onSelect() { } }));
    assert.equal(wraps.DriverCommandPit.render(buttons, { props: { context: ["RaceSim", "PlayerCar1"] } }), buttons, "a host that can set the car up leaves the game's own button");
    set(closed);
    order({ car: 4, command: "pit_release", args: { value: true }, at: now });
    set({ ...state, notices: [{ id: 10, kind: "order_refused", text: "The host's game refused your pit_release order: the car's own release hold is on (x)" }, ...state.notices] });
    assert.deepEqual(plain(pit.set), { pitStopState: 6 }, "the send out button comes back");

    now += 20000;
    tick();
    assert.equal(bar().children[0], stock.children[0], "the name comes back");
    assert.ok(![...open].some((x) => x.what === "timer"), "no timer without an order");
    order({ car: 4, command: "pace", args: { value: 0 }, at: now });
    set({ ...guest, live: null });
    assert.deepEqual([...open].map((x) => x.what), ["kit"], "a room that ended keeps no hold on the game");
    off();
    assert.equal(open.size, 0);
    assert.equal(watchers.length, 0);
});

const STOCK_ROW = node("div", { className: "DriverRow_root" }, node("div", { className: "DriverRow_labelContainer" },
    node("div", { className: "DriverRow_carLabel" }, "CAR 1"),
    node("div", { className: "DriverRow_positionContainer" }, node("div", { className: "DriverRow_label" }, "VERSTAPPEN"))));

// The game's set-up screen in a guest's game: car 4 is its first car, car 5 its second.
function setUpScreen() {
    now = 50000;
    const w = { rows: [], removed: 0, redrawn: 0, read: [], watchers: [], state: null, stage: null, at: 1 };
    const native = {
        create: () => ({
            wrap: (id, name, spec) => { const x = { id, name, ...spec, redraw() { w.redrawn++; } }; w.rows.push(x); return x; },
            remove() { w.removed++; },
        }),
        inside: nativeModule().inside,
    };
    const literal = (t) => { w.read.push(t); return "[STRING_LITERAL:Value=|" + t + "|]"; };
    w.mod = load({ h: node, model: { gameText: literal }, use: () => () => { } }, { enter() { }, stop() { } }, native);
    w.order = (id, state, over) => ({ id, car: 4, command: "car_setup", pressed_at: id, state, reason: "", at: now, ...over });
    w.live = (orders, session) => ({ room: { code: "A" }, notices: [], live: { me: "b", race: orders && { session: session || null, orders }, members: [{ id: "a", name: "Ari", host: true }, { id: "b", name: "Bea" }] } });
    w.store = {
        get: () => w.state,
        watch: (select, fn) => { const x = { select, fn, last: select(w.state) }; w.watchers.push(x); return () => { w.watchers = w.watchers.filter((y) => y !== x); }; },
    };
    w.set = (next) => { w.state = next; w.watchers.slice().forEach((x) => { const v = x.select(w.state); if (v !== x.last) { x.last = v; x.fn(v); } }); };
    const values = { "RaceSim/PlayerCar1/driverIndex": 11, "RaceSim/PlayerCar2/driverIndex": 12, "RaceSim/PlayerCar1/index": 4, "RaceSim/PlayerCar2/index": 5, "DriverData/11/staffID": 77, "DriverData/12/staffID": 78 };
    w.std = {
        h: node, preact: { Component }, screen: { view: "RaceWeekend" }, race: { session: { kind: "practice", timeRemaining: 60 } },
        every: () => ({ remove() { } }), native: { on: () => ({ remove() { } }) },
        game: { require: () => Promise.resolve({}), peek: () => null, data: {
            get: (at, prop, or) => { const k = [...at, prop].join("/"); return k in values ? values[k] : or; },
            watch: (at, prop, fn) => { if (prop === "currentStage") { w.stage = fn; fn(w.at); } return { remove() { } }; },
        } },
    };
    // What a car's row says of its orders: beside the car's number, then behind the driver's name.
    w.words = (slot) => {
        const row = w.rows.filter((x) => x.name === "DriverRowSkin").at(-1);
        const props = { carNumber: slot, staffID: 76 + slot };
        if (!row || !row.when(props))
            return null;
        const [label, place] = row.render(STOCK_ROW, { props }).children[0].children;
        return label.children[1].children.concat(place.children.slice(1)).map((c) => c.children[0]);
    };
    return w;
}

test("the set-up screens name what became of an order beside its car, and hand over to the session", async () => {
    const w = setUpScreen();
    const { mod, rows, set, live, order, std, store } = w;
    w.state = live([order(1, "ok"), order(2, "sent")]);
    const off = mod.mount(std, store);
    const row = rows.find((r) => r.name === "DriverRowSkin");
    const mine = { carNumber: 1, staffID: 77 };
    const words = () => w.words(1);
    assert.deepEqual(words(), ["Set-up:", "sent"]);
    const drawn = row.render(STOCK_ROW, { props: mine }).children[0];
    assert.equal(drawn.children[0].children[0].children[0], "CAR 1", "the game's own words stay");
    assert.equal(drawn.children[1], STOCK_ROW.children[0].children[1]);
    assert.equal(STOCK_ROW.children[0].children[0].children[0], "CAR 1");
    assert.equal(row.when({ carNumber: 1, staffID: 99 }), false, "another driver's row");
    assert.equal(row.when({ carNumberLabel: "[RESERVE]", staffID: 77 }), false);
    assert.equal(row.when({ carNumber: 2, staffID: 78 }), false, "the other car has no order");

    set(live([order(1, "ok"), order(2, "sent"), order(3, "refused", { command: "pace", reason: "car 4: the session has not started" })]));
    assert.deepEqual(words(), ["Pace:", "refused", "Session not started"]);
    assert.ok(w.redrawn > 0);
    w.stage(2);
    assert.equal(words(), null, "the stage it was for is over");

    set(live([order(4, "refused", { reason: "the session had already started" })]));
    set(live(w.state.live.race.orders, "P2"));
    assert.equal(w.removed, 1, "the set-up screens get their row back");
    const bar = rows.find((r) => r.name === "DriverPanelTopBar");
    const top = node("div", {}, node("div", { className: "DriverPanelTopBar_label" }, "VERSTAPPEN"));
    assert.equal(bar.render(top, { props: { playerCar: 1, driverIndex: 11 } }).children[0].children[0], "This car: Session has started", "the driver panel goes on with it");
    set(live(w.state.live.race.orders));
    const again = rows.filter((r) => r.name === "DriverRowSkin").at(-1);
    assert.notEqual(again, row);
    assert.equal(again.when(mine), false, "an order of the session before");
    set(live([order(1, "sent")]));
    assert.equal(again.when(mine), true, "a room joined again counts from one");
    off();
    assert.equal(w.watchers.length, 0);
});

// What the room of 24 December had for a guest at its race preparation, all of it settled long before.
const OLD_ORDERS = (w) => [
    w.order(1, "refused", { car: 5, command: "car_driver", reason: "car 5: that session is over" }),
    w.order(2, "refused", { command: "car_driver", reason: "car 4: that session is over" }),
    w.order(8, "ok"),
    w.order(9, "refused", { car: 5, command: "pit_release", reason: "car 5: There isn't enough fuel left for another run." }),
    w.order(10, "refused", { car: 5, command: "pit_release", reason: "car 5: There isn't enough fuel left for another run." }),
];

test("race preparation says nothing of a refused driver or send out from an earlier session", () => {
    const quiet = (w, why) => assert.deepEqual([w.words(1), w.words(2)], [null, null], why);
    const open = (state) => { const w = setUpScreen(); w.at = 9; w.state = state(w); w.mod.mount(w.std, w.store); return w; };

    quiet(open((w) => w.live(OLD_ORDERS(w))), "a page that opens with the room there");
    for (const before of [() => ({}), (w) => ({ ...w.live(null), live: null }), (w) => w.live(null)]) {
        const w = open(before);
        w.set(w.live(OLD_ORDERS(w)));
        quiet(w, "a page that opens before the room says anything");
        w.set(w.live([...OLD_ORDERS(w), w.order(11, "refused", { command: "pace", reason: "the session has not started" })]));
        assert.deepEqual(w.words(1), ["Pace:", "refused", "Session not started"], "a new one still shows");
    }
    const w = open((x) => x.live(OLD_ORDERS(x)));
    w.set(w.live(null));
    w.set(w.live(OLD_ORDERS(w)));
    quiet(w, "a room that had no race for a moment");
    w.set(w.live(OLD_ORDERS(w), "Q2"));
    w.set(w.live(null));
    w.set(w.live(OLD_ORDERS(w)));
    quiet(w, "a session that ended with the room's race gone");
});

test("an order of a session is no order for the next one, also when nobody ever answered it", () => {
    const w = setUpScreen();
    const list = [w.order(1, "ok"), w.order(2, "sent", { command: "pit_release" }), w.order(3, "sent", { command: "attack" })];
    assert.equal(model.beforeStart(list, 1, 4, false), null);
    const setup = [w.order(4, "sent", { stage: 6 })];
    assert.equal(model.beforeStart(setup, 1, 4, false, 9), null, "the room says it was for another stage");
    assert.equal(model.beforeStart(setup, 1, 4, false, 6).state, "sent");
    assert.equal(model.beforeStart([w.order(4, "sent")], 1, 4, false, 9).state, "sent", "an older launcher doesn't say");
});

test("another room starts its orders anew", () => {
    const w = setUpScreen();
    w.state = w.live([w.order(1, "refused", { reason: "that session is over" })]);
    w.mod.mount(w.std, w.store);
    w.set({ ...w.live([w.order(5, "refused", { reason: "that session is over" })]), room: { code: "B" } });
    assert.equal(w.words(1), null);
    w.set({ ...w.live([w.order(5, "refused"), w.order(6, "sent")]), room: { code: "B" } });
    assert.deepEqual(w.words(1), ["Set-up:", "sent"]);
});

test("the reason beside a car is plain text, and stays inside the row", () => {
    const w = setUpScreen();
    w.state = w.live([]);
    w.mod.mount(w.std, w.store);
    w.set(w.live([w.order(1, "refused", { reason: "the session had already started" })]));
    assert.deepEqual(w.words(1), ["Set-up:", "refused", "Session has started"]);
    assert.doesNotMatch(JSON.stringify(w.words(1)), /STRING_LITERAL/);
    assert.deepEqual(w.read.slice(-1), ["Session has started"], "kit still loads its letters");
    const row = w.rows.find((x) => x.name === "DriverRowSkin").render(STOCK_ROW, { props: { carNumber: 1, staffID: 77 } });
    assert.equal(row.children[0].attributes.className, "DriverRow_labelContainer f1m-orders-box");
    assert.equal(row.children[0].children[1].children[0].children[0], "VERSTAPPEN", "the driver's name stays");
    const rule = (name) => css.split("\n").find((l) => l.startsWith(name + " {")) || "";
    for (const name of [".f1m-orders-box", ".f1m-orders-car", ".f1m-orders-status.early", ".f1m-orders-why"])
        assert.match(rule(name), /min-width: 0;.*overflow: hidden/, name);
    assert.match(rule(".f1m-orders-why"), /flex: 1 1 0;.*text-overflow: ellipsis; white-space: nowrap/);
});
