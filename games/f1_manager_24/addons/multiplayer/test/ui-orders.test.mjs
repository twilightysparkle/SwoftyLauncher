import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";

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
    assert.equal(model.lineOf(g.t.view(5), {}).reason, "Car isn't in the session");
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
    assert.equal(g.t.view(4).why, "Last set-up still being fitted");
});

test("a set-up that can't change in this session is refused at once", () => {
    const g = game({ fixed: true });
    g.press("setup_submit", {});
    assert.equal(g.state(), "refused");
    assert.equal(g.t.view(4).why, "Set-up only before a session");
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
    assert.equal(g.t.view(4).why, "Session hasn't started");
});

test("an unknown reason and orders that stay in the player's own game", () => {
    assert.equal(model.plainReason("0x2233430 faulted"), "Host's game said no");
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
                watch: (at, _p, fn) => { if (at[1] === "PlayerCar1") fn(2); return handle("watch"); },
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
    assert.deepEqual(toasts, ["You can't change the set-up during a session yet. Set the car up before the session starts."]);
    assert.equal(bar().children[0].children[0], "VER: Set-up only before a session");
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
