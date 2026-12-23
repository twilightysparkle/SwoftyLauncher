import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { placeIn } from "./place-module.mjs";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const source = fs.readFileSync(path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer/mp/race.js"), "utf8");
const plain = (v) => JSON.parse(JSON.stringify(v));

function load(globals = {}, Kit = {}, Motion = {}) {
    let made = null;
    vm.runInNewContext(source, { define: (_d, f) => { made = f(Kit, Motion, placeIn(globals)); }, Promise, setTimeout, clearTimeout, Date, console, ...globals });
    return made;
}

const { model } = load();
const { facts, changes, ending, createQueue, compose, createStage, openCases, rulingsFor, rulingBody, topicMessage, panelModel } = model;

const ALEX = { id: "a", name: "Alex", team: 2, host: true, connected: true };
const SAM = { id: "s", name: "Sam", team: 1, connected: true };
const KIM = { id: "k", name: "Kim", team: 4, connected: true };
const room = (me, members, race = {}, more = {}) => ({ room: { code: "X" }, topics: [], live: { me, members, race: { session: "Race", rate: 1, asks: [], ...race }, ...more } });
const diff = (a, b) => plain(changes(facts(a), facts(b)));

function clock() {
    let now = 1000;
    let jobs = [];
    return {
        now: () => now,
        later: (ms, fn) => { const j = { at: now + ms, fn }; jobs.push(j); return () => { jobs = jobs.filter((x) => x !== j); }; },
        run(ms) {
            const end = now + ms;
            for (;;) {
                const j = jobs.filter((x) => x.at <= end).sort((x, y) => x.at - y.at)[0];
                if (!j) break;
                jobs = jobs.filter((x) => x !== j);
                now = j.at;
                j.fn();
            }
            now = end;
        },
        left: () => jobs.length,
    };
}

function stage() {
    const c = clock();
    const log = [];
    const s = { busy: false, c, log };
    s.stage = createStage(createQueue(), { now: c.now, later: c.later, busy: () => s.busy, draw: (x) => { s.shown = x; log.push(x ? x.phase + " " + x.view.text : "none"); } });
    return s;
}

test("a guest hears of the host's speed, a player who drops and one who comes back, but never of themself", () => {
    assert.equal(diff(room("s", [ALEX, SAM]), room("s", [ALEX, SAM], { rate: 4 }))[0].kind, "rate");
    assert.equal(diff(room("a", [ALEX, SAM]), room("a", [ALEX, SAM], { rate: 4 })).length, 0, "the host set it");
    const gone = diff(room("a", [ALEX, SAM]), room("a", [ALEX, { ...SAM, connected: false }]));
    assert.deepEqual(gone.map((m) => [m.kind, m.name]), [["lost", "Sam"]]);
    assert.equal(diff(room("s", [ALEX, SAM]), room("s", [ALEX, { ...SAM, connected: false }])).length, 0);
    assert.equal(diff(room("a", [ALEX]), room("a", [ALEX, SAM]))[0].kind, "joined");
    assert.deepEqual(plain(changes(null, facts(room("a", [ALEX])))), [], "the first look says nothing");
});

test("a pause is said only when the room says who paused, and not to the one who did", () => {
    const run = room("s", [ALEX, SAM]);
    const held = room("s", [ALEX, SAM], { paused: { by: "a" } });
    assert.equal(diff(run, held)[0].paused, true);
    assert.equal(diff(held, run)[0].paused, false);
    assert.equal(diff(room("a", [ALEX, SAM]), room("a", [ALEX, SAM], { paused: { by: "a" } })).length, 0);
    assert.equal(diff(run, run).length, 0);
});

test("the end of a session is announced in its last minutes or laps only", () => {
    const s = { inSession: true, state: "active", kind: "race", totalLaps: 57 };
    assert.equal(ending({ ...s, lap: 54 }), null);
    assert.equal(ending({ ...s, lap: 55 }).text, "3 laps to go");
    assert.equal(ending({ ...s, lap: 57 }), null, "the game has its own last lap banner");
    assert.equal(ending({ ...s, kind: "qualifying", acronym: "Q2", timeRemaining: 118 }).text, "Q2 ends in 2 minutes");
    assert.equal(ending({ ...s, kind: "qualifying", timeRemaining: 300 }), null);
    assert.equal(ending({ ...s, lap: 55, redFlag: true }), null);
});

test("the most important message goes first, then the oldest", () => {
    const q = createQueue();
    q.push({ kind: "joined", person: "k", name: "Kim" }, 0);
    q.push({ kind: "ending", text: "3 laps to go" }, 0);
    q.push({ kind: "decision", id: "1", text: "x" }, 0);
    q.push({ kind: "decision", id: "2", text: "y" }, 0);
    assert.equal(q.push({ kind: "decision", id: "2", text: "y" }, 0), false, "the same ruling once");
    assert.deepEqual([q.next(1), q.next(1), q.next(1), q.next(1)].map((x) => x.id || x.kind), ["1", "2", "ending", "joined"]);
    assert.equal(q.next(1), null);
});

test("repeats merge and a change nobody saw is not told", () => {
    const q = createQueue();
    q.push({ kind: "lost", person: "s", name: "Sam", team: 1 }, 0);
    q.push({ kind: "lost", person: "k", name: "Kim", team: 4 }, 0);
    const both = compose(q.next(1));
    assert.equal(both.title, "Sam and Kim");
    assert.equal(both.team, null);
    q.push({ kind: "lost", person: "s", name: "Sam" }, 0);
    assert.equal(q.push({ kind: "back", person: "s", name: "Sam" }, 1), false);
    q.push({ kind: "pause", name: "Alex", paused: true }, 0);
    assert.equal(q.push({ kind: "pause", name: "Alex", paused: false }, 1), false);
    q.push({ kind: "rate", name: "Alex", rate: 2, from: 1 }, 0);
    q.push({ kind: "rate", name: "Alex", rate: 4, from: 2 }, 0);
    assert.equal(q.size(), 1);
    assert.equal(q.push({ kind: "rate", name: "Alex", rate: 1, from: 4 }, 0), false, "back at the speed everyone knows");
    assert.equal(q.size(), 0);
    q.push({ kind: "rate", name: "Alex", rate: 2, from: 1 }, 0);
    assert.equal(q.next(6001), null, "an old speed is not news");
});

test("a message follows the game's timing and the next one waits its turn", () => {
    const s = stage();
    s.stage.say({ kind: "fia", id: "1", text: "one" });
    s.stage.say({ kind: "fia", id: "2", text: "two" });
    s.c.run(6500);
    assert.deepEqual(s.log, ["show one", "unroll one", "hide one", "none"]);
    s.c.run(400);
    assert.equal(s.shown.view.text, "two");
    s.c.run(10000);
    assert.equal(s.c.left(), 0, "nothing runs once all is said");
});

test("ours waits for the game's banner and leaves the moment the game has one", () => {
    const s = stage();
    s.busy = true;
    s.stage.say({ kind: "decision", id: "1", text: "ruling" });
    s.c.run(5000);
    assert.equal(s.log.length, 0);
    s.busy = false;
    s.c.run(500);
    assert.equal(s.shown.view.text, "ruling");
    s.c.run(1000);
    s.busy = true;
    s.stage.yieldNow();
    assert.equal(s.shown, null, "gone in the same step");
    s.c.run(5000);
    assert.equal(s.shown, null);
    s.busy = false;
    s.c.run(500);
    assert.equal(s.shown.view.text, "ruling", "a ruling cut short comes back");
    s.stage.yieldNow();
    s.c.run(20000);
    assert.equal(s.shown, null, "once");
});

test("a new pause state or a ruling does not wait behind small news", () => {
    const s = stage();
    s.stage.say({ kind: "pause", name: "Alex", paused: true });
    s.c.run(1000);
    s.stage.say({ kind: "pause", name: "Alex", paused: false });
    s.c.run(800);
    assert.equal(s.shown.item.paused, false);
    s.c.run(10000);
    s.stage.say({ kind: "joined", person: "k", name: "Kim" });
    s.stage.say({ kind: "decision", id: "1", text: "ruling" });
    s.c.run(800);
    assert.equal(s.shown.view.text, "ruling");
    s.stage.stop();
    assert.equal(s.shown, null);
    assert.equal(s.c.left(), 0);
});

test("topics: everyone sees a ruling, only the host sees a report", () => {
    const names = () => "Norris";
    const ruling = { id: 4, topic: "racecontrol.decision", body: { car: 3, decision: "time_penalty", seconds: 5 } };
    assert.equal(topicMessage(ruling, false, names).text, "Norris: 5 second penalty");
    const report = { id: 5, topic: "racecontrol.report", from: "Sam", body: { id: 1, car: 3, kind: "contact", lap: 12 } };
    assert.equal(topicMessage(report, false, names), null);
    assert.equal(topicMessage(report, true, names).text, "Sam reports contact, lap 12");
    assert.equal(topicMessage({ id: 6, topic: "racecontrol.command", body: {} }, true, names), null);
});

test("a case closes with its ruling", () => {
    const report = { id: 5, topic: "racecontrol.report", from: "Sam", body: { id: 1, car: 3, kind: "contact", lap: 12 } };
    assert.equal(openCases([report]).length, 1);
    assert.equal(openCases([report, { id: 6, topic: "racecontrol.decision", body: { report: 1, car: 4, decision: "none" } }]).length, 1);
    assert.equal(openCases([report, { id: 6, topic: "racecontrol.decision", body: { report: 1, car: 3, decision: "none" } }]).length, 0);
});

test("a deleted lap is offered only with the career's race and driver, and carries both", () => {
    const target = { report: 1, car: 3, driver: 77, lap: 12 };
    assert.deepEqual(rulingsFor(target, null).map((r) => r.id).join(), "none,warning");
    assert.equal(rulingsFor({ ...target, driver: null }, 127).length, 2);
    const lap = rulingsFor(target, 127).find((r) => r.id === "lap");
    assert.deepEqual(plain(rulingBody(target, lap, 127)), { report: 1, car: 3, decision: "lap_deleted", race: 127, driver: 77, lap: 12 });
    assert.equal(rulingsFor({ ...target, lap: null }, 127).some((r) => r.id === "lap"), false);
});

test("the panel lists what waits: reports, and speeds the race doesn't run at yet", () => {
    const report = { id: 5, topic: "racecontrol.report", from: "Sam", body: { id: 1, car: 3, kind: "contact", lap: 12 } };
    const m = panelModel({ ...room("a", [ALEX, SAM, KIM], { asks: [{ member: "s", rate: 4 }, { member: "k", rate: 1 }] }), topics: [report] }, { inSession: true, lap: 3, totalLaps: 57, label: "Race" });
    assert.equal(m.sub, "Race, lap 3 of 57");
    assert.deepEqual(plain(m.asks), [{ id: "s", name: "Sam", rate: 4 }]);
    assert.equal(m.cases.length, 1);
    assert.equal(panelModel(null, null).cases.length, 0);
});

function world(view = "RaceWeekend") {
    const live = { mounts: 0, listeners: 0, signals: 0 };
    const handlers = {};
    const signal = () => { const f = []; return { f, add: (x) => { f.push(x); live.signals++; }, remove: (x) => { f.splice(f.indexOf(x), 1); live.signals--; } }; };
    const cancel = signal();
    const shot = signal();
    const sent = [];
    const mods = {
        "project/modules/raceWeekend/RaceWeekendEvents": { SimPauseChange: (...a) => sent.push(a) },
        "project/modules/raceWeekend/RaceView": { onRaceScreenshotView: shot },
        "common/core/Input": { onShouldBlockInput: cancel },
        "common/core/InputTypes": { InputName: { Cancel: "UI_Cancel" } },
    };
    const on = (n, f) => { (handlers[n] = handlers[n] || []).push(f); live.listeners++; return { remove() { handlers[n].splice(handlers[n].indexOf(f), 1); live.listeners--; } }; };
    const mounted = [];
    const missing = new Set();
    const std = {
        screen: { view }, log: { warn() {}, error(...a) { throw new Error(a.join(" ")); } },
        preact: { Component: class { constructor(p) { this.props = p; } setState(s) { Object.assign(this.state, s); } } },
        h: (type, props, ...children) => ({ type, props: props || {}, children }),
        race: { session: { inSession: true, state: "active", kind: "race", stage: 9, lap: 1, totalLaps: 57 }, cars: [{ carId: 3, teamId: 2, driver: { code: "NOR", lastName: "Norris", staffId: 77 } }] },
        events: { on }, game: { require: (p) => { throw new Error("loads " + p); }, peek: (p) => (missing.has(p) ? null : mods[p] || null), engine: { on } },
        ui: { mount(area, C, props) { live.mounts++; const m = { area, C, props, update(p) { Object.assign(m.props, p); }, remove() { live.mounts--; mounted.splice(mounted.indexOf(m), 1); } }; mounted.push(m); return m; } },
    };
    let state = room("a", [ALEX, SAM]);
    const watchers = [];
    const topics = [];
    const store = {
        get: () => state,
        watch(sel, fn) { const w = () => fn(sel(state)); watchers.push(w); live.listeners++; return () => { watchers.splice(watchers.indexOf(w), 1); live.listeners--; }; },
        on(_n, fn) { topics.push(fn); live.listeners++; return () => { live.listeners--; }; },
    };
    const parts = {};
    ["Title", "Text", "Row", "Button", "PlayerName", "TeamMark", "Panel", "Tile", "IconButton"].forEach((k) => { parts[k] = k; });
    const Kit = { ...parts, h: std.h, ready: () => Promise.resolve(true), use: () => { live.kit = 1; return () => { live.kit = 0; }; }, cls: (...a) => a.filter(Boolean).join(" "), teamVar: () => "", teamColour: () => ({ fill: "#FF8000", ink: "#15151E" }) };
    const document = { querySelector: () => null };
    const mod = load({ document }, Kit, { enter() {}, stop() {} });
    return { document, live, handlers, missing, sent, std, store, mounted, topics, cancel, mod, set(s) { state = s; watchers.slice().forEach((w) => w()); } };
}

const flat = (n) => (Array.isArray(n) ? n.flatMap(flat) : n && typeof n === "object" ? [n, ...flat(n.children)] : []);
const tick = () => new Promise((r) => setTimeout(r, 5));

test("the host goes from a driver to a decision step by step, and nothing is left behind", async () => {
    const w = world();
    const acts = [];
    const act = { entrants: () => Promise.resolve({ ok: false }), rate: (a) => { acts.push(a); return Promise.resolve({ ok: true }); }, topic: (a) => { acts.push(a); return Promise.resolve({ ok: true }); } };
    const remove = w.mod.mount(w.std, w.store, act);
    await tick();
    const [banner, entry] = w.mounted;
    assert.equal(entry.props.on, true);

    w.set(room("a", [ALEX, { ...SAM, connected: false }]));
    assert.equal(banner.props.shown.view.title, "Sam");
    const drawn = banner.C({ std: w.std, ...banner.props });
    assert.ok(flat(drawn).some((n) => /RaceControlNotification_root accent show/.test(n.props.className)));
    w.handlers.OnNotificationChanged[0](["RaceSim", "Events", "5"]);
    assert.equal(banner.props.shown, null, "the game's banner takes the place");

    entry.props.open();
    const page = w.mounted.find((m) => m !== entry && m !== banner);
    assert.equal(entry.props.on, false);
    const view = new page.C({ std: w.std });
    const nodes = () => flat(view.render());
    const panel = () => nodes().find((n) => n.type === "Panel").props;
    const tiles = () => nodes().filter((n) => n.type === "Tile").map((n) => n.props);
    const button = (label) => nodes().find((n) => n.type === "Button" && n.props.label === label).props;
    const cancel = () => w.cancel.f[0]({ inputName: "UI_Cancel" });
    button("Choose a driver").onSelect();
    assert.deepEqual(plain(tiles().map((t) => t.label)), ["NOR"]);
    tiles()[0].onSelect();
    assert.equal(panel().title, "Norris");
    assert.deepEqual(plain(tiles().map((t) => t.label)), ["No further action", "Warning"], "no penalties without the career's ids");
    assert.equal(button("Choose a decision").disabled, true);
    tiles()[1].onSelect();
    assert.equal(tiles()[1].selected, true);
    button("Warn Norris").onSelect();
    assert.deepEqual(plain(acts), [{ topic: "racecontrol.decision", body: { report: null, car: 3, decision: "warning" } }]);
    await tick();
    assert.equal(panel().title, "Race control");
    assert.ok(nodes().some((n) => n.children.includes("Norris: warning")), "says what was decided");

    button("Choose a driver").onSelect();
    tiles()[0].onSelect();
    assert.equal(w.cancel.f[0]({ inputName: "UI_Confirm" }), false);
    assert.equal(cancel(), true);
    assert.equal(panel().sub, "Choose a driver", "Back goes one step back");
    cancel();
    assert.equal(panel().title, "Race control");
    cancel();
    assert.equal(entry.props.on, true, "and then closes the panel");
    assert.equal(cancel(), false, "and is the game's again");

    assert.equal(w.mod.isOpen(), false);
    entry.props.open();
    assert.equal(w.mounted.length, 3);
    assert.equal(w.mod.isOpen(), true);
    w.handlers.screen[0]({ id: "other" });
    assert.equal(w.mounted.length, 2, "a screen change closes it");
    assert.equal(w.mod.isOpen(), false);
    entry.props.open();

    remove();
    remove();
    assert.deepEqual(w.live, { mounts: 0, listeners: 0, signals: 0, kit: 0 });
    assert.equal(w.mod.isOpen(), false, "also when the room ends with the panel open");
});

test("two named players fit the banner, one keeps the whole name", () => {
    const w = world();
    const titles = [];
    const remove = w.mod.mount(w.std, w.store, {});
    const LONG = [{ ...ALEX, name: "Alexandria Featherst" }, { ...SAM, name: "Bartholomew Longname" }];
    w.set(room("a", LONG));
    w.set(room("a", LONG.map((m) => ({ ...m, connected: false }))));
    const title = w.mounted[0].props.shown.view.title;
    assert.ok(title.length <= 11 * 2 + 5, title);
    remove();
});

test("a page of the game closes the race control panel and takes its button, and a toast takes our message", async () => {
    const w = world();
    const up = new Set();
    w.document.querySelector = (what) => ([...up].some((c) => what.split(", ").includes(c)) ? {} : null);
    w.std.screen.current = "weekend";
    const remove = w.mod.mount(w.std, w.store, {});
    await tick();
    const [banner, entry] = w.mounted;
    const poll = () => w.handlers.poll.forEach((f) => f());
    entry.props.open();
    assert.equal(w.mod.isOpen(), true);
    up.add(".DataViewContent_root");
    poll();
    assert.deepEqual([w.mod.isOpen(), entry.props.on], [false, false]);
    up.clear();
    poll();
    assert.equal(entry.props.on, true);
    w.set(room("a", [ALEX, { ...SAM, connected: false }]));
    assert.ok(banner.props.shown);
    up.add(".Notification_root");
    poll();
    assert.equal(banner.props.shown, null);
    remove();
});

test("outside the race weekend nothing is mounted", () => {
    const w = world("TeamManagement");
    w.mod.mount(w.std, w.store, {})();
    assert.deepEqual(w.live, { mounts: 0, listeners: 0, signals: 0 });
});

test("a game script that isn't loaded yet is never asked for, only met once the game has it", () => {
    const w = world();
    const view = "project/modules/raceWeekend/RaceView";
    w.missing.add(view);
    const remove = w.mod.mount(w.std, w.store, {});
    const before = w.live.signals;
    const poll = () => { for (let i = 0; i < 4; i++) w.handlers.poll[0](); };
    poll();
    assert.equal(w.live.signals, before);
    w.missing.delete(view);
    poll();
    poll();
    assert.equal(w.live.signals, before + 1, "met once");
    remove();
    assert.equal(w.live.signals, 0);
    assert.ok(!/game\.require\(/.test(source));
});

test("every ruling has a button that says what it does", () => {
    const target = { report: 1, car: 3, driver: 77, lap: 12 };
    const said = rulingsFor(target, 127).map((r) => model.rulingOffer(rulingBody(target, r, 127), "Norris"));
    assert.equal(said.length, 3);
    assert.ok(said.every((x) => /Norris/.test(x) && !/undefined|null|NaN/.test(x)), said.join());
    assert.equal(said[2], "Delete lap 12 of Norris");
});

test("a report leads straight to its driver and every decision once the career's ids are known", () => {
    const w = world();
    const report = { id: 5, topic: "racecontrol.report", from: "Sam", body: { id: 1, car: 3, kind: "contact", lap: 12 } };
    w.set({ ...room("a", [ALEX, SAM]), topics: [report], racecontrol: { entrants: { race: 127 } } });
    const sent = [];
    const remove = w.mod.mount(w.std, w.store, { topic: (a) => { sent.push(a); return Promise.resolve({ ok: true }); } });
    assert.equal(w.mounted[1].props.count, 1);
    w.mounted[1].props.open();
    const view = new w.mounted[2].C({ std: w.std });
    const nodes = () => flat(view.render());
    nodes().find((n) => n.type === "Row").props.onSelect();
    const tiles = nodes().filter((n) => n.type === "Tile");
    assert.deepEqual(plain(tiles.map((t) => t.props.label)), ["No further action", "Warning", "Delete the lap"]);
    assert.equal(nodes().find((n) => n.type === "Panel").props.sub, "Sam reports contact, lap 12");
    tiles[2].props.onSelect();
    nodes().find((n) => n.type === "Button" && /^Delete lap 12 of Norris/.test(n.props.label)).props.onSelect();
    assert.deepEqual(plain(sent[0].body), { report: 1, car: 3, decision: "lap_deleted", race: 127, driver: 77, lap: 12 });
    view.setState({ step: "decision", target: { ...view.state.target, direct: true } });
    view.back();
    assert.equal(view.state.step, "reports", "back from a report skips the driver list");
    remove();
});

// What the room module writes into the career: changes_career() in its penalty.rs.
const CHANGES_CAREER = ["time_penalty", "drive_through", "stop_go", "position_drop", "disqualified"];

test("no penalty that changes the career is offered or sent, also from a proposal or a choice kept from before", async () => {
    assert.equal(model.RULINGS.some((r) => CHANGES_CAREER.includes(r.decision)), false);
    for (const seconds of [5, 10, undefined]) {
        const w = world();
        const proposal = { id: 8, topic: "racecontrol.proposal", from: "", body: { driver: 77, race: 127, seconds } };
        w.set({ ...room("a", [ALEX, SAM]), topics: [proposal], racecontrol: { entrants: { race: 127 } } });
        const sent = [];
        const remove = w.mod.mount(w.std, w.store, { topic: (a) => { sent.push(a); return Promise.resolve({ ok: true }); } });
        w.mounted[1].props.open();
        const view = new w.mounted[2].C({ std: w.std });
        const nodes = () => flat(view.render());
        const row = nodes().find((n) => n.type === "Row").props;
        assert.doesNotMatch(row.title, /penalt/i);
        row.onSelect();
        assert.equal(view.state.ruling, null, "nothing is chosen in advance");
        const send = () => nodes().filter((n) => n.type === "Button").pop().props;
        for (const ruling of ["time5", "time10", "drive", "stopgo", "grid3", "grid5", "dsq"]) {
            view.setState({ ruling });
            assert.equal(send().disabled, true, ruling);
            assert.equal(send().label, "Choose a decision");
        }
        nodes().filter((n) => n.type === "Tile")[1].props.onSelect();
        send().onSelect();
        await tick();
        assert.deepEqual(sent.map((a) => a.body.decision), ["warning"]);
        assert.ok(!nodes().some((n) => n.type === "Row"), "the proposal is settled");
        remove();
    }
});
