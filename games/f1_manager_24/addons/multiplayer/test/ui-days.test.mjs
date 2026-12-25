import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";
import { nativeModule, focusable } from "./native-module.mjs";
import { Words } from "./words-module.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const source = fs.readFileSync(path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer/mp/days.js"), "utf8");
const plain = (x) => JSON.parse(JSON.stringify(x));
const flush = async () => { for (let i = 0; i < 12; i++) await Promise.resolve(); };

const h = (nodeName, attributes, ...children) => ({ nodeName, attributes: attributes || undefined, children: children.flat(9).filter((c) => c !== null && c !== undefined && c !== false) });

function load() {
    let factory = null;
    const timers = new Map();
    let at = 1_000_000;
    let seq = 0;
    const listeners = {};
    const moved = [];
    const win = {
        addEventListener: (n, f) => { (listeners[n] = listeners[n] || []).push(f); },
        removeEventListener: (n, f) => { listeners[n] = (listeners[n] || []).filter((x) => x !== f); },
    };
    const clock = {
        now: () => at,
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
        open: () => timers.size,
    };
    vm.runInNewContext(source, {
        define: (_d, f) => { factory = f; },
        window: win,
        Date: { now: clock.now },
        setTimeout: (fn, ms) => { timers.set(++seq, { fn, at: at + ms }); return seq; },
        clearTimeout: (id) => timers.delete(id),
        Promise,
    });
    const Kit = { h, cls: (...a) => a.filter(Boolean).join(" "), teamVar: (t) => "team" + t, use: () => () => { Kit.released = true; }, Title: function Title() {}, released: false };
    const Motion = { enter: (el, kind) => moved.push(kind), leave: () => Promise.resolve(true), stop() {} };
    return { days: factory(Kit, Motion, nativeModule(), Words), clock, listeners, moved, Kit };
}

const { model } = load().days;
const NOW = 5_000_000;

function room(change = {}, day = {}) {
    return {
        room: { code: "F1-TEST" }, error: null, link: { state: "live" },
        live: {
            me: "a", notices: [], race: null, host_left: false,
            members: [
                { id: "a", name: "Ari", team: 1, host: true, connected: true, ready: false },
                { id: "b", name: "Bea", team: 2, connected: true, ready: false },
            ],
            day: { date: "2026-02-23", advancing: false, waiting_for: ["b", "a"], can_advance_without: false, ...day },
            ...change,
        },
    };
}

const seats = (...changes) => room().live.members.map((m, i) => ({ ...m, ...(changes[i] || {}) }));
const decide = (state, more = {}) => {
    const d = model.decide({ view: model.select(state), advance: 3, running: false, pending: null, said: null, now: NOW, ...more });
    return d && plain(d);
};

test("without a room, or before its live game, the button is the game's own", () => {
    assert.equal(decide(null), null);
    assert.equal(decide({ room: null }), null);
    assert.equal(decide({ room: { code: "x" }, live: null }), null);
});

test("host and guest press to be ready and press again to take it back", () => {
    for (const me of ["a", "b"]) {
        const d = decide(room({ me }));
        assert.deepEqual([d.label, d.press], ["I'm ready, 0 of 2", "ready"]);
        assert.equal(d.sub, null, "the game's own second row stays");
    }
    const d = decide(room({ members: seats({ ready: true }) }, { waiting_for: ["b"] }));
    assert.deepEqual([d.label, d.press, d.sub], ["Ready, 1 of 2", "unready", "Waiting for Bea"]);
});

test("the last player to press is told that everyone waits, but not before the room has said so", () => {
    assert.equal(decide(room({ members: seats({}, { ready: true }) }, { waiting_for: ["a"] })).sub, "Everyone else is ready");
    assert.equal(decide(room({}, { waiting_for: [] })).sub, null);
});

test("the second row says who is missing: one by name with what keeps them, several by name", () => {
    const of = (bea, extra = []) => decide(room({ members: seats({ ready: true }, bea).concat(extra) }, { waiting_for: ["b"].concat(extra.map((m) => m.id)), can_advance_without: true })).sub;
    assert.equal(of({}), "Waiting for Bea");
    assert.equal(of({ connected: false }), "Bea is away");
    assert.equal(of({ blocked: "no career.live" }), "Bea can't play");
    const more = ["Cy", "Dee", "Eve"].map((name) => ({ id: name, name, team: 3, connected: true }));
    assert.equal(of({}, more.slice(0, 1)), "Waiting for Bea and Cy");
    assert.equal(of({}, more), "Waiting for Bea, Cy and 2 more");
});


test("names that don't fit the row become a number, never a cut or a second line", () => {
    const long = ["Alexandria Featherstonehaugh", "WWWWWWWWWWWWWWWWWWWWWWWW", "Bartholomew-Maximilian von Testenburg"].map((name, i) => ({ id: "x" + i, name, team: 3, connected: true }));
    const of = (people) => decide(room({ members: seats({ ready: true }).slice(0, 1).concat(people) }, { waiting_for: people.map((m) => m.id) })).sub;
    assert.equal(of(long), "Waiting for 3 players");
    assert.equal(of(long.slice(0, 1)), "Waiting for Alexandria Featherstonehaugh");
    assert.equal(of(long.slice(1, 2)), "Waiting for 1 player");
    assert.equal(of([{ ...long[1], connected: false }]), "Waiting for 1 player");
    assert.equal(decide(room({ me: "b", host_left: true, members: seats({ name: long[0].name }) })).label, "Waiting for the host");
    assert.equal(decide(room({ me: "b" }, { auto: { at_ms: NOW + 5000, without: ["a"] } })).sub, "Going on without Ari in 5 s");
});


test("an automatic continue is counted down only when the room gives its time", () => {
    const d = decide(room({}, { auto: { at_ms: NOW + 11_200, without: ["b"] } }));
    assert.deepEqual([d.sub, d.left], ["Going on without Bea in 12 s", 12]);
    assert.equal(decide(room({}, { auto: { without: ["b"] } })).left, null);
    assert.equal(decide(room({}, { without_after_s: 30 })).left, null);
});

test("a blocker is named in plain words, keeps the game's press and wins over ready", () => {
    const ready = room({ members: seats({ ready: true }) }, { waiting_for: ["b"] });
    for (const [advance, label] of [[1, "Answer a mail"], [5, "Set your race targets"], [15, "Choose your sponsors"]]) {
        const d = decide(ready, { advance });
        assert.deepEqual([d.label, d.press], [label, "stock"]);
    }
});

test("each empty post is called what the game calls it", () => {
    // The game's advance types 6 to 10, whose own texts are No Driver, No Technical Chief, No Head of Aerodynamics, No Race Engineer and No Sporting Director.
    const posts = { 6: "Sign a driver", 7: "Hire a technical chief", 8: "Hire a head of aerodynamics", 9: "Hire a race engineer", 10: "Hire a sporting director" };
    for (const [advance, label] of Object.entries(posts)) {
        const d = decide(room(), { advance: Number(advance) });
        assert.deepEqual([d.mode, d.label, d.press], ["blocker", label, "stock"]);
    }
});

test("into a race weekend the press stays the game's for host and guest", () => {
    for (const me of ["a", "b"])
        assert.deepEqual([decide(room({ me }), { advance: 42 }).press, decide(room({ me }), { advance: 42 }).label], ["stock", "I'm ready, 0 of 2"]);
    assert.equal(decide(room({ me: "b", members: seats({}, { ready: true }) }, { waiting_for: ["a"] }), { advance: 42 }).press, "unready");
    const late = decide(room({ me: "b", race: { gate: null } }), { advance: 42 });
    assert.deepEqual([late.label, late.sub, late.press], ["Join Ari", "The race weekend is on", "stock"]);
});

test("a spectator, also one known only by the seat, watches and is never waited for", () => {
    for (const seat of [{ spectator: true }, { team: -1 }]) {
        const members = seats({}, seat);
        const d = decide(room({ me: "b", members }));
        assert.deepEqual([d.label, d.press, d.sub], ["Watching", "none", "Waiting for Ari"]);
        assert.equal(model.missing(model.select(room({ members }))).length, 0);
    }
});

test("a lost host, a pause and a game that isn't live keep only the button's own label", () => {
    assert.deepEqual(decide(room({ me: "b", host_left: true })), { mode: "hold", label: "Waiting for Ari", sub: "Not connected", press: "none" });
    assert.deepEqual(decide(room({ me: "b", not_live: "why" })), { mode: "hold", label: "Waiting for the room", sub: "Not live yet", press: "none" });
    const d = decide(room({ paused: { member: "b", name: "Bea", capability: "race.puppet" } }, { can_advance_without: true }));
    assert.deepEqual(d, { mode: "turn", label: "I'm ready, 0 of 2", sub: null, press: "ready", left: null });
});

test("many names are shortened the way the menu does it", () => {
    const of = (n) => Words.names(["A", "B", "C", "D"].slice(0, n).map((name) => ({ name })));
    assert.deepEqual([of(1), of(2), of(3), of(4)], ["A", "A and B", "A, B and C", "A, B and 2 more"]);
});

test("every wait that takes no press says what it is", () => {
    const waits = [
        room({ me: "b", host_left: true }),
        room({ me: "b", blocked: "the game has no career.live", day: null }),
        room({ me: "b", not_live: "this game is taking the host's career" }),
        room({ race: { gate: null } }),
        room({ me: "b" }, { advancing: true }),
    ];
    for (const w of waits) {
        const d = decide(w);
        assert.equal(d.press, "none");
        assert.ok(d.label, JSON.stringify(d));
    }
});

test("an old or unstarted room gives the press to the game and says what is wrong", () => {
    const silent = decide({ ...room(), error: "The launcher isn't answering. Keep it open while you play in a room." });
    assert.deepEqual([silent.press, silent.label], ["game", "Continue"]);
    assert.equal(decide({ ...room(), link: { state: "closed" } }).press, "game");
    const starting = decide(room({ notices: [{ kind: "stuck", text: "Stuck: one seat is empty" }] }, { date: null, waiting_for: [] }));
    assert.deepEqual([starting.press, starting.sub], ["game", "Stuck: one seat is empty"]);
    assert.equal(decide({ ...room(), error: "The room refused it." }).press, "ready");
});

test("the moment plays once for a day, also when the running state was missed, and never on the first look", () => {
    const see = (memory, day, ready) => model.moment(memory, model.select(room({ members: seats({ ready }) }, day)));
    let m = see(null, { advancing: true }, true);
    assert.equal(m.play, false);
    m = see(see(null, {}, true), { advancing: true }, true);
    assert.equal(m.play, true);
    m = see(m, {}, true);
    m = see(m, { advancing: true }, true);
    assert.equal(m.play, false);
    m = see(m, { date: "2026-02-24" }, false);
    assert.equal(m.play, false);
    assert.equal(see(see(m, { date: "2026-02-24" }, true), { date: "2026-02-25" }, false).play, true);
    assert.equal(see(m, { date: "2026-02-25" }, false).play, false);
});

// A small copy of the shape of the game's button: a wrapper around the class that draws.
function gameButton() {
    const ContinueButton = function ContinueButton() {};
    const events = [];
    class Inner {
        constructor() {
            this.state = { advanceType: 3, isAdvancing: false };
            this.draws = 0;
            this.onSelect = () => events.push("stock");
        }
        setState(s) { this.state = { ...this.state, ...s }; }
        render(props, state) {
            return h("div", { className: "ContinueButtonContainer_root" }, h("div", { className: "ContinueButtonContainer_content" },
                h(ContinueButton, { advanceType: state.isAdvancing ? 4 : state.advanceType, manualFocusKey: "k", label: "[CONTINUE]", subLabel: "stock", onSelect: this.onSelect, disabled: false })));
        }
        forceUpdate() { this.draws++; this.tree = this.render({}, this.state); }
        button() { return this.tree.children[0].children[0].attributes; }
        beside() { return this.tree.children[0].children.length - 1; }
    }
    const Wrapped = focusable(Inner, h);
    class Panel { render() { return h("div", {}, h(ContinueButton, { advanceType: 4, manualFocusKey: "k", label: "Stop", disabled: false })); } }
    return { Inner, Wrapped, Panel, events };
}

async function mounted(first = room(), stuck = null, env = load()) {
    const g = gameButton();
    const stockRender = g.Inner.prototype.render;
    const calls = [];
    const errors = [];
    let answer = { ok: true, reason: null };
    let watcher = null;
    let pressed = null;
    let hud = false;
    let values = null;
    const std = {
        screen: { view: "TeamManagement" },
        log: { error: (m, e) => errors.push([m, e]), warn: (m) => errors.push([m]) },
        flow: { onContinue: (fn) => { pressed = fn; return { remove() { pressed = null; } }; } },
        ui: { mount: () => { throw new Error("nothing is drawn outside the button"); } },
        game: {
            require: (id) => id === stuck ? new Promise(() => {}) : Promise.resolve({
                "project/components/ContinueButtonContainer": { ContinueButtonContainer: g.Wrapped },
                "project/modules/teamManagement/TimeProgressionPanel": { TimeProgressionPanel: g.Panel },
                "common/core/DataStore": { getValue: (...a) => (values ? values(...a) : hud) },
                "common/core/Engine": { sendEvent: (n) => g.events.push(n) },
            }[id] || null),
        },
    };
    const store = { get: () => first, watch: (select, fn) => { watcher = (s) => fn(select(s)); return () => { watcher = null; }; } };
    const act = { ready: (a) => { calls.push(["ready", a.ready]); return Promise.resolve(answer); }, advance: (a) => { calls.push(["advance", plain(a.without)]); return Promise.resolve(answer); } };
    const stop = env.days.mount(std, store, act);
    await flush();
    const button = new g.Inner();
    button.base = {};
    button.forceUpdate();
    return { ...env, g, button, calls, errors, stop, stockRender, set: (s) => watcher && watcher(s), answer: (a) => { answer = a; }, corePress: () => pressed && pressed(), hud: (v) => { hud = v; }, data: (f) => { values = f; }, watching: () => !!watcher || !!pressed };
}

test("the press shows at once, reaches the room, and a second one takes it back", async () => {
    const t = await mounted();
    t.button.button().onSelect();
    assert.deepEqual([t.button.button().label, t.button.button().subLabel], ["Ready, 1 of 2", "Press again if you're not done"]);
    await flush();
    t.clock.pass(4100);
    assert.equal(t.button.button().subLabel, "Waiting for Bea");
    t.set(room({ members: seats({ ready: true }) }, { waiting_for: ["b"] }));
    t.button.button().onSelect();
    assert.equal(t.button.button().label, "I'm ready, 0 of 2");
    await flush();
    assert.deepEqual(t.calls, [["ready", true], ["ready", false]]);
    assert.deepEqual(t.g.events, []);
    assert.deepEqual(t.errors, []);
});

test("a press the room never answers opens the button again with a reason", async () => {
    const t = await mounted();
    t.button.button().onSelect();
    await flush();
    t.clock.pass(8100);
    assert.deepEqual([t.button.button().label, t.button.button().subLabel], ["I'm ready, 0 of 2", "The room didn't answer. Press again"]);
    t.clock.pass(6100);
    assert.equal(t.button.button().subLabel, "stock");
});

test("a refusal is shown, and a lost launcher hands the press to the game", async () => {
    const t = await mounted();
    t.answer({ ok: false, reason: "The host's career is still loading" });
    t.button.button().onSelect();
    await flush();
    assert.equal(t.button.button().subLabel, "The host's career is still loading");
    assert.deepEqual(t.g.events, []);
    t.answer({ ok: false, reason: "The launcher isn't answering. Keep it open while you play in a room." });
    t.button.button().onSelect();
    await flush();
    assert.deepEqual(t.g.events, ["AdvanceToNextEvent"]);
});

test("a press the core reports from elsewhere counts as ready", async () => {
    const t = await mounted();
    t.corePress();
    assert.equal(t.button.button().label, "Ready, 1 of 2");
    assert.deepEqual(t.calls, []);
});

test("the game's own running flag that no day follows doesn't leave the button on Stop", async () => {
    const t = await mounted();
    t.button.setState({ isAdvancing: true });
    t.button.forceUpdate();
    assert.equal(t.button.button().label, "I'm ready, 0 of 2");
    t.button.setState({ advanceType: 1 });
    t.button.forceUpdate();
    t.button.button().onSelect();
    assert.deepEqual([t.button.state.isAdvancing, t.g.events], [false, ["stock"]]);
});


test("the shared moment plays inside the button and never outlives the room", async () => {
    const all = (day) => room({ members: seats({ ready: true }, { ready: true }) }, { waiting_for: [], ...day });
    const start = async () => {
        const t = await mounted(all());
        t.set(all({ advancing: true }));
        const b = t.button.button();
        assert.deepEqual([b.label, b.subLabel, b.disabled, t.button.beside()], ["Everyone is ready", "The days go on", false, 0]);
        b.onSelect();
        await flush();
        assert.deepEqual([t.calls, t.g.events], [[], []]);
        return t;
    };
    let t = await start();
    t.clock.pass(1500);
    assert.deepEqual([t.button.button().label, t.button.button().disabled], ["Days are running", true]);
    t = await start();
    t.stop();
    assert.deepEqual([t.button.button().label, t.clock.open()], ["[CONTINUE]", 0]);
});

test("the calendar's Stop is off while the room runs the days", async () => {
    const t = await mounted();
    const button = () => new t.g.Panel().render({}, {}).children[0].attributes;
    assert.equal(button().label, "Stop");
    t.set(room({}, { advancing: true }));
    assert.deepEqual([button().label, button().disabled], ["Days are running", true]);
    t.stop();
    assert.equal(button().label, "Stop");
});

test("the button does not wait for a calendar panel that never loads", async () => {
    const t = await mounted(room(), "project/modules/teamManagement/TimeProgressionPanel");
    assert.notEqual(t.g.Inner.prototype.render, t.stockRender);
    t.stop();
    assert.equal(t.g.Inner.prototype.render, t.stockRender);
});

test("leaving the room gives the stock button back and leaves nothing behind", async () => {
    const t = await mounted();
    t.button.button().onSelect();
    t.stop();
    await flush();
    assert.equal(t.g.Inner.prototype.render, t.stockRender);
    assert.equal(Object.hasOwn(t.g.Inner.prototype, "componentWillUnmount"), false);
    assert.deepEqual([t.button.button().label, t.button.beside()], ["[CONTINUE]", 0]);
    assert.equal(t.clock.open(), 0);
    assert.equal(t.watching(), false);
    assert.equal(t.Kit.released, true);
});

test("an error in the drawing gives the game's button back for good, once logged", async () => {
    const t = await mounted();
    t.Kit.cls = () => { throw new Error("broken"); };
    t.button.forceUpdate();
    t.button.forceUpdate();
    assert.equal(t.button.button().label, "[CONTINUE]");
    t.button.button().onSelect();
    assert.deepEqual(t.g.events, ["stock"]);
    assert.equal(t.errors.length, 1);
});

test("the label survives every redraw the game makes, and only the game's own days bring them", async () => {
    const t = await mounted();
    const seen = () => [t.button.button().label, t.button.beside()];
    for (let i = 0; i < 5; i++) {
        t.button.setState({ eventName: "event" + i, daysUntilEvent: i });
        t.button.forceUpdate();
        assert.deepEqual(seen(), ["I'm ready, 0 of 2", 0]);
    }
    t.button.setState({ advanceType: 21 });
    t.button.forceUpdate();
    assert.deepEqual(seen(), ["[CONTINUE]", 0]);
    t.button.setState({ advanceType: 3 });
    t.button.forceUpdate();
    assert.deepEqual(seen(), ["I'm ready, 0 of 2", 0]);
    const again = new t.g.Inner();
    again.forceUpdate();
    assert.equal(again.button().label, "I'm ready, 0 of 2");
    assert.deepEqual(t.errors, []);
});

test("names reach the game's button through kit, so their letters have a font and brackets stay text", async () => {
    const env = load();
    const seen = [];
    env.Kit.model = { gameText: (x) => { seen.push(x); return "<" + x + ">"; } };
    const t = await mounted(room({ members: seats({ ready: true }, { name: "[STOP] Привет" }) }, { waiting_for: ["b"] }), null, env);
    const b = t.button.button();
    assert.deepEqual([b.label, b.subLabel], ["<Ready, 1 of 2>", "<Waiting for [STOP] Привет>"]);
    assert.ok(seen.includes("Waiting for [STOP] Привет"));
    assert.match(b.modifiers, /(^| )f1m-days( |$)/);
    t.stop();
    assert.equal(t.button.button().modifiers, undefined);
});

test("the count stands in the first row and fits it, so the game's next event keeps the second", () => {
    const many = Array.from({ length: 10 }, (_, i) => ({ id: "p" + i, name: "P" + i, team: 1, connected: true, ready: true }));
    const d = decide(room({ me: "x", members: many.slice(1).concat([{ id: "x", name: "X", team: 2, connected: true, ready: false }]) }, { waiting_for: ["x", "p1"] }));
    assert.deepEqual([d.label, d.sub], ["I'm ready, 9 of 10", null]);
    assert.ok(Words.width("I'm ready, 10 of 10") <= 17);
});

test("host and guest read the same count, without a spectator, and a player alone reads none", () => {
    const members = seats({}, { ready: true }).concat([{ id: "s", name: "Sam", team: -1, connected: true, ready: false }]);
    assert.equal(decide(room({ members }, { waiting_for: ["a"] })).sub, "Everyone else is ready");
    assert.equal(decide(room({ me: "b", members }, { waiting_for: ["a"] })).label, "Ready, 1 of 2");
    assert.equal(decide(room({ members }, { waiting_for: ["a"] }), { advance: 42 }).sub, "Everyone else is ready");
    const all = seats({ ready: true }, { ready: true });
    for (const me of ["a", "b"])
        assert.deepEqual([decide(room({ me, members: all }, { waiting_for: [] })).label, decide(room({ me, members: all }, { waiting_for: [] })).sub], ["Ready, 2 of 2", "Everyone is ready"]);
    const alone = decide(room({ members: seats().slice(0, 1) }, { waiting_for: ["a"] }));
    assert.deepEqual([alone.label, alone.sub], [null, null]);
});

test("a guest whose game takes the host's career reads whose it is and can't press", () => {
    for (const kind of ["importing", "joining"])
        for (const advance of [3, 42]) {
            const members = seats({ ready: true });
            assert.deepEqual(decide(room({ me: "b", members, not_live: "why", not_live_kind: kind }), { advance }), { mode: "hold", label: kind === "importing" ? "Loading Ari's career" : "Waiting for Ari", sub: "1 of 2 ready", press: "none" });
        }
    assert.equal(decide(room({ me: "b", not_live: "why", not_live_kind: "importing", members: seats({ name: "W".repeat(30) }) })).label, "Loading the host's career");
});

test("no state of a live room leaves the game's own Continue or Stop to a player", () => {
    const states = [
        [room({ me: "b" }), { running: true }],
        [room({ me: "b" }, { advancing: true }), { running: true }],
        [room({ me: "b", day: null }), {}],
        [room({ me: "b" }), { advance: 4 }],
        [room({ me: "b", day: null }), { advance: 42 }],
    ];
    for (const [state, more] of states)
        assert.ok(decide(state, more) && decide(state, more).label, JSON.stringify(more));
    for (const me of ["a", "b"])
        assert.deepEqual([decide(room({ me }), { running: true }).label, decide(room({ me }), { running: true }).press], ["Days are running", "none"]);
});

const GONE = { id: "9", kind: "host", text: "The host has been gone for 5 minutes, so Continue works in your game again. When the host is back, their career replaces these days.", at: 200 };

test("a guest whom the core lets play on without the host has the game's own button and Stop back", () => {
    for (const change of [{ me: "b" }, { me: "b", members: seats({}, { spectator: true }) }])
        for (const more of [{}, { running: true }, { advance: 42 }, { advance: 1 }]) {
            assert.equal(decide({ ...room({ ...change, host_left: true }), notices: [GONE] }, more), null);
            assert.equal(decide(room({ ...change, host_left: true, notices: [GONE] }), more), null);
        }
    const again = { id: "10", kind: "host", text: "The host's launcher is gone.", at: 300 };
    assert.equal(decide({ ...room({ me: "b", host_left: true }), notices: [again, GONE] }).press, "none", "gone a second time");
    assert.equal(decide({ ...room({ me: "b" }), notices: [GONE] }).press, "ready", "the host is back");
});

test("a guest who plays on alone can stop the days in the calendar", async () => {
    const t = await mounted(room({ me: "b" }));
    const button = () => new t.g.Panel().render({}, {}).children[0].attributes;
    t.hud(true);
    assert.equal(button().disabled, true);
    t.set({ ...room({ me: "b", host_left: true }), notices: [GONE] });
    assert.deepEqual([button().label, button().disabled, t.button.button().label], ["Stop", false, "[CONTINUE]"]);
});

test("a player the list doesn't have yet can press, and the press goes to the core", () => {
    assert.deepEqual([decide(room({ me: "nobody" })).label, decide(room({ me: "nobody" })).press], ["I'm ready", "game"]);
    assert.equal(decide(room({ me: "nobody" }), { advance: 42 }).press, "stock");
    assert.equal(decide(room({ me: "nobody" }), { running: true }).press, "none");
});

test("a press the core kept before the room's live part came doesn't leave the game's Stop", async () => {
    const t = await mounted({ ...room(), live: null });
    t.button.setState({ isAdvancing: true });
    t.button.forceUpdate();
    assert.deepEqual([t.button.button().label, t.button.button().advanceType], ["[CONTINUE]", 3]);
    t.set(room({ me: "b" }));
    t.button.forceUpdate();
    assert.equal(t.button.button().label, "I'm ready, 0 of 2");
});

test("a button without a press is disabled and has the still look, one with a press has not", async () => {
    const t = await mounted(room({ me: "b", not_live: "why", not_live_kind: "importing" }));
    const look = () => { const b = t.button.button(); return [b.disabled, /(^| )f1m-days-still( |$)/.test(b.modifiers)]; };
    assert.deepEqual(look(), [true, true]);
    t.set(room({ me: "b" }));
    assert.deepEqual(look(), [false, false]);
    t.set(room({ me: "b" }, { advancing: true }));
    t.clock.pass(1500);
    assert.deepEqual(look(), [true, true]);
});

test("the calendar's Stop is off whenever the game's days run in a room", async () => {
    const t = await mounted();
    const button = () => new t.g.Panel().render({}, {}).children[0].attributes;
    t.hud(true);
    assert.deepEqual([button().label, button().disabled], ["Days are running", true]);
    t.set({ ...room(), link: { state: "closed" } });
    assert.equal(button().label, "Stop");
});

test("the room's button is on without a switch", () => {
    const index = fs.readFileSync(path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer/mp/index.js"), "utf8");
    assert.match(index, /\{ id: "days" \}/);
});

const enter = (step, more = {}) => ({ entering: { id: 7, step, waiting_for: [], go: false, ...more } });
const says = (d) => [d.label, d.sub, d.press];

test("into the weekend: one press each with a counter, taken back by a second one", () => {
    for (const me of ["a", "b"]) {
        assert.deepEqual(says(decide(room({ me }), { advance: 42 })), ["I'm ready, 0 of 2", "To the race weekend", "stock"]);
        const mine = me === "a" ? [{ ready: true }] : [{}, { ready: true }];
        const other = me === "a" ? ["b", "Bea"] : ["a", "Ari"];
        assert.deepEqual(says(decide(room({ me, members: seats(...mine) }, { waiting_for: [other[0]] }), { advance: 42 })), ["Ready, 1 of 2", "Waiting for " + other[1], "unready"]);
    }
    const alone = decide(room({ members: seats().slice(0, 1) }), { advance: 42 });
    assert.deepEqual([alone.label, alone.press], [null, "stock"], "alone the button is the game's own");
});

test("who is waited for is named with what he does, when the room knows it", () => {
    const of = (bea, me = "a") => decide(room({ me, members: seats({ ready: true }, bea) }, { waiting_for: ["b"] })).sub;
    assert.equal(of({ where: "factory" }), "Bea is in the factory");
    assert.equal(of({ where: "home" }), "Waiting for Bea");
    assert.equal(of({ where: "factory", connected: false }), "Bea is away");
    assert.equal(of({ step: "targets", where: "weekend" }), "Bea is choosing race targets");
    assert.equal(of({ career: "loading", step: "targets" }), "Bea is loading your career");
    assert.equal(of({ career: "coming" }), "Bea waits for your career");
});

test("everyone goes in together: each step has its words and no press, until this game is let in", () => {
    const at = (me, step, more) => says(decide(room({ me }, enter(step, more)), { advance: 42 }));
    assert.deepEqual(at("a", "merging"), ["Everyone is ready", "Putting the careers together", "none"]);
    assert.deepEqual(at("b", "loading", { waiting_for: ["b"] }), ["Loading Ari's career", "Everyone is ready", "none"]);
    assert.deepEqual(at("a", "loading", { waiting_for: ["b"] }), ["Everyone is ready", "Bea loads the career", "none"]);
    assert.deepEqual(at("b", "host"), ["Everyone is ready", "Ari goes in first", "none"]);
    assert.deepEqual(at("b", "you", { go: true }), ["Everyone is ready", "Into the race weekend", "none"]);
    assert.deepEqual(at("b", "you"), ["To the race weekend", "Everyone is ready", "stock"]);
    assert.equal(decide(room({ me: "b" }, enter("you")), { advance: 1 }).label, "Answer a mail", "what keeps him out is said, and its press works");
});

test("a career on its way locks the button, also when the host is in the weekend already", () => {
    const live = { me: "b", not_live: "taking it", not_live_kind: "importing" };
    for (const race of [null, { gate: null }])
        assert.deepEqual(says(decide(room({ ...live, race }), { advance: 42 })), ["Loading Ari's career", "0 of 2 ready", "none"]);
    assert.deepEqual(says(decide(room({ me: "b", not_live: "x", not_live_kind: "own_weekend" }), { advance: 42 })), [null, "Not live yet", "stock"]);
});

test("a guest who can't choose sponsors keeps the current ones, after a look at the choice", () => {
    const day = { keeps_sponsors: true };
    const at = (change, more) => says(decide(room({ me: "b", ...change }, { ...day }), { advance: 15, ...more }));
    assert.equal(at({})[0], "Choose your sponsors");
    assert.deepEqual(at({}, { looked: true }), ["Keep the current sponsors", "Your choice is still open", "ready"]);
    assert.deepEqual(at({ members: seats({}, { ready: true }) }).slice(0, 3), ["Ready, 1 of 2", "Waiting for Ari", "unready"]);
    assert.equal(decide(room({ me: "b", members: seats({}, { ready: true }) }), { advance: 15, looked: true }).label, "Choose your sponsors", "an older room, or a day that asks for it");
});

test("the room's word lets this page make the game's own press, once for each time", async () => {
    const t = await mounted(room({ me: "b" }));
    let next = 42;
    const chosen = { 1: 0, 2: 2 };
    t.data((path, key) => (key === "advanceType" ? next : key === "nextRaceID" ? 9 : key === "difficulty" ? chosen[path[2]] : false));
    const go = (id, more) => t.set(room({ me: "b" }, enter("you", { id, go: true, ...more })));
    go(1);
    go(1);
    await flush();
    assert.deepEqual(t.g.events, ["AdvanceToNextEvent"]);
    t.set(room({ me: "b" }, enter("you", { id: 1 })));
    next = 1;
    go(2);
    assert.equal(t.g.events.length, 1, "a mail comes first, and it is his");
    next = 5;
    chosen[2] = -1;
    go(3);
    assert.equal(t.g.events.length, 1, "targets that are missing are his to choose");
    chosen[2] = 1;
    go(4);
    go(4);
    assert.deepEqual(t.g.events.slice(1), ["stock"], "with both there the game's page with them opens");
    assert.deepEqual(t.errors, []);
    t.stop();
});
