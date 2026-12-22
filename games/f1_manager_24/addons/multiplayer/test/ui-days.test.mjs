import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";
import { nativeModule, focusable } from "./native-module.mjs";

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
    return { days: factory(Kit, Motion, nativeModule()), clock, listeners, moved, Kit };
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
        assert.deepEqual([d.label, d.press], ["I'm ready", "ready"]);
        assert.equal(d.sub, null, "the game's own second row stays");
    }
    const d = decide(room({ members: seats({ ready: true }) }, { waiting_for: ["b"] }));
    assert.deepEqual([d.label, d.press, d.sub], ["Ready", "unready", "Waiting for Bea"]);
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

test("into a race weekend the press stays the game's for host and guest", () => {
    for (const me of ["a", "b"])
        assert.deepEqual([decide(room({ me }), { advance: 42 }).press, decide(room({ me }), { advance: 42 }).label], ["stock", null]);
    assert.equal(decide(room({ me: "b", members: seats({}, { ready: true }) }, { waiting_for: ["a"] }), { advance: 42 }).press, "unready");
    assert.equal(decide(room({ me: "b", race: { gate: null } }), { advance: 42 }), null);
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
    assert.deepEqual(decide(room({ me: "b", host_left: true })), { mode: "hold", label: "Waiting for Ari", sub: "", press: "none" });
    assert.deepEqual(decide(room({ me: "b", not_live: "why" })), { mode: "hold", label: "Waiting for the room", sub: "", press: "none" });
    const d = decide(room({ paused: { member: "b", name: "Bea", capability: "race.puppet" } }, { can_advance_without: true }));
    assert.deepEqual(d, { mode: "turn", label: "I'm ready", sub: null, press: "ready", left: null });
});

test("many names are shortened the way the menu does it", () => {
    const of = (n) => model.names(["A", "B", "C", "D"].slice(0, n).map((name) => ({ name })));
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
    const std = {
        log: { error: (m, e) => errors.push([m, e]), warn: (m) => errors.push([m]) },
        flow: { onContinue: (fn) => { pressed = fn; return { remove() { pressed = null; } }; } },
        ui: { mount: () => { throw new Error("nothing is drawn outside the button"); } },
        game: {
            require: (id) => id === stuck ? new Promise(() => {}) : Promise.resolve({
                "project/components/ContinueButtonContainer": { ContinueButtonContainer: g.Wrapped },
                "project/modules/teamManagement/TimeProgressionPanel": { TimeProgressionPanel: g.Panel },
                "common/core/DataStore": { getValue: () => hud },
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
    return { ...env, g, button, calls, errors, stop, stockRender, set: (s) => watcher && watcher(s), answer: (a) => { answer = a; }, corePress: () => pressed && pressed(), hud: (v) => { hud = v; }, watching: () => !!watcher || !!pressed };
}

test("the press shows at once, reaches the room, and a second one takes it back", async () => {
    const t = await mounted();
    t.button.button().onSelect();
    assert.deepEqual([t.button.button().label, t.button.button().subLabel], ["Ready", "Press again if you're not done"]);
    await flush();
    t.clock.pass(4100);
    assert.equal(t.button.button().subLabel, "Waiting for Bea");
    t.set(room({ members: seats({ ready: true }) }, { waiting_for: ["b"] }));
    t.button.button().onSelect();
    assert.equal(t.button.button().label, "I'm ready");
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
    assert.deepEqual([t.button.button().label, t.button.button().subLabel], ["I'm ready", "The room didn't answer. Press again"]);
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
    assert.equal(t.button.button().label, "Ready");
    assert.deepEqual(t.calls, []);
});

test("the game's own running flag that no day follows doesn't leave the button on Stop", async () => {
    const t = await mounted();
    t.button.setState({ isAdvancing: true });
    t.button.forceUpdate();
    assert.equal(t.button.button().label, "I'm ready");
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
        assert.deepEqual(seen(), ["I'm ready", 0]);
    }
    t.button.setState({ advanceType: 21 });
    t.button.forceUpdate();
    assert.deepEqual(seen(), ["[CONTINUE]", 0]);
    t.button.setState({ advanceType: 3 });
    t.button.forceUpdate();
    assert.deepEqual(seen(), ["I'm ready", 0]);
    const again = new t.g.Inner();
    again.forceUpdate();
    assert.equal(again.button().label, "I'm ready");
    assert.deepEqual(t.errors, []);
});

test("names reach the game's button through kit, so their letters have a font and brackets stay text", async () => {
    const env = load();
    const seen = [];
    env.Kit.model = { gameText: (x) => { seen.push(x); return "<" + x + ">"; } };
    const t = await mounted(room({ members: seats({ ready: true }, { name: "[STOP] Привет" }) }, { waiting_for: ["b"] }), null, env);
    const b = t.button.button();
    assert.deepEqual([b.label, b.subLabel], ["<Ready>", "<Waiting for [STOP] Привет>"]);
    assert.ok(seen.includes("Waiting for [STOP] Привет"));
    assert.match(b.modifiers, /(^| )f1m-days( |$)/);
    t.stop();
    assert.equal(t.button.button().modifiers, undefined);
});
