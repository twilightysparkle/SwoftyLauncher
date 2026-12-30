import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";
import { layer, layered } from "./layer-module.mjs";
import { nativeModule } from "./native-module.mjs";

const mp = path.join(path.dirname(fileURLToPath(import.meta.url)), "../ui/swofty/addons/swofty.f1m-multiplayer/mp");
const source = fs.readFileSync(path.join(mp, "strip.js"), "utf8");
const plain = (x) => JSON.parse(JSON.stringify(x));
const flush = async () => { for (let i = 0; i < 20; i++) await Promise.resolve(); };
const h = (nodeName, attributes, ...children) => ({ nodeName, attributes: attributes || undefined, children: children.flat(9).filter((c) => c !== null && c !== undefined && c !== false) });

function load(layers = []) {
    let made = null;
    let at = 0;
    let seq = 0;
    const timers = new Map();
    const clock = {
        now: () => at,
        open: () => timers.size,
        later: (fn, ms) => timers.set(++seq, { fn, at: at + ms }),
        pass(ms) {
            const end = at + ms;
            for (;;) {
                const due = [...timers].filter(([, t]) => t.at <= end).sort((a, b) => a[1].at - b[1].at)[0];
                if (!due)
                    break;
                timers.delete(due[0]);
                at = due[1].at;
                due[1].fn();
            }
            at = end;
        },
    };
    vm.runInNewContext(source, {
        define: (_d, f) => { made = f(nativeModule(layered(layers))); }, Promise,
        Date: Object.assign(function (ms) { return new Date(ms); }, { UTC: Date.UTC, now: () => at }),
        setTimeout: (fn, ms) => { timers.set(++seq, { fn, at: at + ms }); return seq; },
        clearTimeout: (id) => timers.delete(id),
    });
    return { Strip: made, clock };
}

const FROM = 45740;
const DATES = { currentDay: FROM, currentDate: [0, 0, 0, 0, 27, 2, 2025] };

// The parts of the game's own panel that the strip drives, with their names and their order of calls.
function gamePanel(events, later, data) {
    const ContinueButton = function ContinueButton() {};
    class TimeProgressionPanel {
        constructor() {
            this.state = { advancing: false, animateHide: false };
            this._days = [];
            this.seen = [];
            this._dateListenerID = 0;
            this.onDayChange = () => events.push("own day");
            this.onDayChangeAnimateComplete = () => events.push("TimelineDayAnimateComplete");
            this.onStopAdvancing = () => events.push("AdvanceToNextEvent");
            this.onAdvancingChange = (on) => {
                events.push(on ? "show" : "hide");
                if (on) {
                    this.setState({ advancing: true });
                    this._dateListenerID = data.getPropertyListener(["Calendar"], "currentDay", this.onDayChange);
                    this.updateCurrentDay();
                    this.getAllDays();
                } else if (data.releaseListener(this._dateListenerID), later) {
                    later(() => this.setState({ advancing: false, animateHide: true }), 500);
                    later(() => this.setState({ animateHide: false }), 1000);
                } else {
                    this.setState({ advancing: false });
                }
            };
        }
        updateCurrentDay() { events.push("own update"); }
        getAllDays() { events.push("own days"); }
        setState(s) {
            this.state = { ...this.state, ...s };
            const last = this.seen[this.seen.length - 1];
            if (this.state.advancing && this.state.currentDay && last !== this.state.currentDay)
                this.seen.push(this.state.currentDay);
        }
        forceUpdate() { this.tree = this.render({}, this.state); }
        render() { return this.state.advancing || this.state.animateHide ? h("div", {}, h(ContinueButton, { advanceType: 4, manualFocusKey: "k", label: "Stop", disabled: false })) : null; }
        button() { this.forceUpdate(); return this.tree.children[0].attributes; }
    }
    return TimeProgressionPanel;
}

const run = (day, change = {}) => ({ run: 7, from: FROM, day: FROM + day, running: true, stopped: null, ...change });
const room = (days, live = {}) => ({
    room: { code: "F1-TEST" }, link: { state: "live" },
    live: { me: "b", race: null, members: [{ id: "a", name: "Ari", host: true }, { id: "b", name: "Bea" }], days, back: null, ...live },
});

async function mounted(first = room(null), { screen = "Drivers", view = "TeamManagement", fades = false, layers = [] } = {}) {
    const env = load(layers);
    const events = [];
    const said = [];
    const errors = [];
    const went = [];
    const listeners = new Map();
    let ids_ = 0;
    const data = {
        getValue: (c, k) => {
            const at = c.join("/");
            if (at === "Calendar")
                return DATES[k];
            if (at === "Calendar/UpcomingDays/0")
                return { day: FROM - 2, dayOfWeek: 2 }[k];
            return at === "Calendar/UpcomingDays/2" ? { day: FROM, dayOfWeek: 4 }[k] : undefined;
        },
        getPropertyListener: (c, k, fn) => { listeners.set(++ids_, { at: c.concat(k).join("/"), fn }); return ids_; },
        releaseListener: (id) => listeners.delete(id),
        setValue: () => { throw new Error("the strip writes nothing"); },
    };
    const Panel = gamePanel(events, fades ? env.clock.later : null, data);
    const panel = new Panel();
    const ids = { 0: "None", 1: "Dashboard", 19: "Drivers", None: 0, Dashboard: 1, Drivers: 19, Staff: 21 };
    const heard = [];
    const nav = { at: ids[screen], get: () => nav.at, set: (id) => went.push(ids[id] || id), onChange: { add: (f) => heard.push(f), remove: (f) => heard.splice(heard.indexOf(f), 1) } };
    const std = {
        screen: { view }, h, log: { warn: (...a) => errors.push(a.join(" ")), error: (...a) => errors.push(a.join(" ")) },
        game: { require: async (id) => ({
            "project/modules/teamManagement/TimeProgressionPanel": { TimeProgressionPanel: Panel },
            "common/core/DataStore": data,
            "common/core/Audio": { onAction: (_c, a) => events.push(a) },
            "project/utils/TeamManagementNavigation": nav,
            "project/data/TeamScreens": { ScreenID: ids },
        }[id] || null) },
    };
    let now = first;
    let watcher = null;
    const store = { get: () => now, watch: (select, fn) => { watcher = () => fn(select(now)); return () => { watcher = null; }; } };
    const stop = env.Strip.mount(std, store, { strip: (a) => said.push(plain(a)) });
    panel.forceUpdate();
    await flush();
    panel.forceUpdate();
    if (watcher)
        watcher();
    return { ...env, panel, Panel, events, said, errors, went, stop, listeners, watching: () => !!watcher || heard.length > 0,
        set: (s) => { now = s; if (watcher) watcher(); } };
}

test("the days pass on the game's own strip in order, and the room hears when the last one is shown", async () => {
    const t = await mounted();
    assert.deepEqual([t.panel.seen, t.said], [[], []]);
    t.set(room(run(0)));
    assert.deepEqual(t.said, [{ run: 7, screen: "Drivers" }]);
    assert.deepEqual(plain(t.panel.state.currentDate), [0, 0, 0, 0, 27, 2, 2025]);
    t.set(room(run(1)));
    assert.equal(t.panel.state.animateDayChange, true, "the game's own slide");
    t.panel.onDayChangeAnimateComplete();
    t.set(room(run(2)));
    t.panel.onDayChangeAnimateComplete();
    assert.deepEqual([t.panel.state.currentDay, plain(t.panel.state.currentDate).slice(4)], [FROM + 2, [1, 3, 2025]], "over the end of a month");
    assert.deepEqual(plain(t.panel._days[0]), { day: FROM + 2, dayInMonth: 1, dayOfWeek: 6, index: 4 });
    assert.equal(t.panel._days.length, 8);
    assert.equal(t.said.length, 1);
    t.set(room(run(2, { running: false })));
    assert.deepEqual(t.said[1], {});
    assert.deepEqual(t.panel.seen, [FROM, FROM + 1, FROM + 2]);
    assert.equal(t.panel.state.advancing, false);
    assert.deepEqual(t.events, ["show", "tick", "tick", "hide"], "nothing of it goes to the game");
    assert.deepEqual([t.errors, t.clock.open()], [[], 0]);
});

test("days that came faster than the word of them are all shown, within a second", async () => {
    const t = await mounted();
    t.set(room(run(12, { running: false })));
    t.clock.pass(900 + 2 * 400);
    assert.deepEqual(t.panel.seen, Array.from({ length: 13 }, (_, i) => FROM + i));
    assert.deepEqual(t.said, [{ run: 7, screen: "Drivers" }, {}]);
    const { pace } = t.Strip.model;
    assert.deepEqual([pace(3, 900), pace(12, 900), pace(100, 900), pace(5, -20)], [200, 75, 40, 40]);
});

test("the same run isn't played twice, and one that went on after a quiet time goes on from the day it had", async () => {
    const t = await mounted();
    t.set(room(run(1)));
    t.panel.onDayChangeAnimateComplete();
    t.clock.pass(20_000);
    assert.equal(t.panel.state.advancing, false, "a host who is gone keeps nobody's game covered");
    t.set(room(run(1), { me: "b" }));
    assert.equal(t.panel.state.advancing, false);
    t.set(room(run(2)));
    t.panel.onDayChangeAnimateComplete();
    assert.deepEqual(t.panel.seen, [FROM, FROM + 1, FROM + 2]);
});

test("its button says why the days stopped and does nothing", async () => {
    const t = await mounted(room(run(1)));
    assert.deepEqual([t.panel.button().label, t.panel.button().disabled], ["Days are running", true]);
    t.panel.onStopAdvancing();
    assert.deepEqual(t.events.filter((e) => /Advance/.test(e)), []);
    const names = [{ id: "a", name: "Ari" }, { id: "b", name: "Bea" }];
    const of = (stopped) => plain(t.Strip.model.words({ running: false, stopped }, names));
    assert.deepEqual(of({ by: "guest_event", for: [{ who: "b", what: "design" }] }), ["Stopped for Bea", "A design is finished"]);
    assert.deepEqual(of({ for: [{ who: "b", what: "constructor" }] }), ["Stopped for Bea", "Their team has news"]);
    assert.deepEqual(of({ for: [{ who: "a", what: "part" }, { who: "b", what: "part" }] }), ["The days stopped", "For Ari and Bea"]);
    assert.deepEqual(of({ by: "blocker", what: "race_weekend", for: [{ who: "b", what: "part" }] }), ["The race weekend starts", "And news for Bea"]);
    assert.deepEqual(of({ by: "blocker", what: "race_weekend" }), ["The days stopped", "The race weekend starts"]);
    assert.deepEqual(of(null), ["The days stopped", "For everyone in the room"]);
});

test("until the strip is gone its button says why the days stopped, and never the game's own Stop", async () => {
    for (const gone of [false, true]) {
        const t = await mounted(room(run(1)), { fades: true });
        t.panel.onDayChangeAnimateComplete();
        t.set(room(run(1, { running: false, stopped: { by: "guest_event", for: [{ who: "b", what: "design" }] } })));
        if (gone)
            t.set({ room: null });
        for (const ms of [0, 400, 200, 300]) {
            t.clock.pass(ms);
            assert.deepEqual([t.panel.button().label, t.panel.button().disabled], ["Stopped for Bea", true]);
        }
        assert.equal(t.panel._stopPressed, true);
        t.clock.pass(200);
        t.panel.forceUpdate();
        assert.equal(t.panel.tree, null);
        t.panel.state = { ...t.panel.state, advancing: true };
        assert.equal(t.panel.button().label, "Stop", "a run of the game's own after it");
        assert.deepEqual(t.errors, []);
    }
});

for (const first of ["the panel", "the room"])
    test("the strip gives way when the guest's own game runs days, and shows those, with " + first + " told first", async () => {
        const t = await mounted(room(run(1)));
        const ours = () => [...t.listeners.values()].filter((l) => l.at === "MainHud/advancing").forEach((l) => l.fn(true));
        const steps = [() => t.panel.onAdvancingChange(true), ours];
        (first === "the panel" ? steps : steps.reverse()).forEach((f) => f());
        assert.deepEqual(t.events.slice(-2), ["own update", "own days"], "the game's own days are read");
        assert.equal(t.panel.state.advancing, true);
        assert.deepEqual([t.panel.button().label, t.panel.button().disabled], ["Stop", false]);
        assert.deepEqual([...t.listeners].map(([id, l]) => [id, l.at]), [[t.panel._dateListenerID, "Calendar/currentDay"]], "one is left, and the panel knows it");
        [...t.listeners.values()].forEach((l) => l.fn(FROM + 1));
        t.panel.onDayChangeAnimateComplete();
        assert.deepEqual(t.events.slice(-2), ["own day", "TimelineDayAnimateComplete"], "a new day of the game's reaches its panel");
        assert.deepEqual([t.said, t.clock.open(), t.errors], [[{ run: 7, screen: "Drivers" }, {}], 0, []]);
        t.set(room(run(1), { me: "b" }));
        t.clock.pass(3000);
        assert.deepEqual([t.events.includes("hide"), t.panel.state.advancing], [false, true]);
        t.stop();
        assert.equal(t.panel.state.advancing, true, "leaving the room doesn't close it either");
    });

test("the panel is the game's again after the run, after the room and with the page", async () => {
    for (const end of [(t) => t.set(room(null)), (t) => t.set({ room: null }), (t) => t.set({ ...room(run(1)), link: { state: "closed" } }), (t) => t.stop()]) {
        const t = await mounted(room(run(1)));
        end(t);
        t.clock.pass(3000);
        assert.equal(t.panel.state.advancing, false);
        assert.deepEqual(["updateCurrentDay", "getAllDays"].filter((k) => Object.hasOwn(t.panel, k)), []);
        t.panel.onStopAdvancing();
        assert.equal(t.events.pop(), "AdvanceToNextEvent");
        assert.deepEqual([t.clock.open(), t.listeners.size], [0, 0]);
        t.stop();
        assert.equal(t.watching(), false);
        assert.deepEqual(t.errors, []);
    }
});

test("after a load the player is back on their page, unless they went somewhere already", async () => {
    let t = await mounted(room(null, { back: "DriverDetails" }), { screen: "Dashboard" });
    assert.deepEqual([t.went, t.said], [["Drivers"], [{}]], "a driver's own page can't open without the driver");
    t = await mounted(room(null, { back: "StaffDetails" }), { screen: "Drivers" });
    assert.deepEqual([t.went, t.said], [[], [{}]]);
    t = await mounted(room(null, { back: "Dashboard" }), { screen: "Dashboard" });
    assert.deepEqual([t.went, t.said], [[], [{}]]);
    const { pageOf } = t.Strip.model;
    assert.deepEqual(["CarWarehouseManufacture", "CarBuild1", "CarEngineering", "HQStaff", "StaffMentality", "ScoutingStaffDetails", "BoardRulesAndRegulationChanges", "CircuitListCircuitInfo", "ContractNegotiationRenewal", ""].map(pageOf),
        ["Cars", "Cars", "Cars", "Headquarters", "Staff", "Scouting", "Board", "CircuitList", null, null]);
});

test("the tutorial's empty layer keeps no player from their page, one that speaks does", async () => {
    let t = await mounted(room(null, { back: "DriverDetails" }), { screen: "Dashboard", layers: [layer(9)] });
    assert.deepEqual(t.went, ["Drivers"]);
    t = await mounted(room(null, { back: "DriverDetails" }), { screen: "Dashboard", layers: [layer(9, "TutorialComms_root")] });
    assert.deepEqual(t.went, []);
});

test("days in a form we don't know show nothing and hold nothing up", async () => {
    for (const days of ["soon", 5, [1], {}, { from: FROM, day: FROM + 1, running: true }, { run: 1, from: "a", day: "b", running: true }, run(-5), run(1e6), run(1.5)]) {
        const t = await mounted(room(days));
        t.clock.pass(3000);
        assert.deepEqual([t.panel.state.advancing, t.said, t.events, t.errors], [false, [], [], []], JSON.stringify(days));
    }
    for (const stopped of ["x", 3, { for: "u1" }, { for: [null, 3, { who: {} }] }]) {
        const t = await mounted(room(run(1, { running: false, stopped, more: 1 })));
        t.clock.pass(3000);
        assert.deepEqual([t.panel.seen, t.said.length, t.panel.state.advancing, t.errors], [[FROM, FROM + 1], 2, false, []]);
    }
});

test("the rooms of the released modules never open the strip", async () => {
    const rooms = path.join(path.dirname(fileURLToPath(import.meta.url)), "rooms");
    const docs = fs.readdirSync(rooms).map((f) => JSON.parse(fs.readFileSync(path.join(rooms, f), "utf8")).doc).filter(Boolean);
    assert.ok(docs.length > 40);
    for (const doc of docs) {
        const t = await mounted({ link: { state: "live" }, ...doc });
        t.clock.pass(60_000);
        assert.deepEqual([t.panel.state.advancing, t.said, t.went, t.events, t.errors], [false, [], [], [], []]);
    }
});

test("a room that says nothing of days, a race and another view change nothing", async () => {
    for (const [state, how] of [[room(undefined)], [room(run(1), { race: {} })], [room(run(1)), { view: "RaceWeekend" }]]) {
        const t = await mounted(state, how);
        t.clock.pass(3000);
        assert.deepEqual([t.panel.state.advancing, t.said, t.events, t.errors], [false, [], [], []]);
    }
});
