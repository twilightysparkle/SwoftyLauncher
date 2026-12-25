import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";
import { focusable, nativeModule } from "./native-module.mjs";
import { Note } from "./note-module.mjs";
import { tableModule } from "./table-module.mjs";
import { Words } from "./words-module.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const dir = path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer/mp");
const source = fs.readFileSync(path.join(dir, "waiting.js"), "utf8");
const css = fs.readFileSync(path.join(dir, "waiting.css"), "utf8");
const plain = (x) => JSON.parse(JSON.stringify(x));

function world() {
    const w = { time: 0, timers: [], moved: [], listeners: [], factory: null };
    w.globals = {
        define: (_deps, f) => { w.factory = f; },
        Promise,
        Date: { now: () => w.time },
        document: { getElementsByTagName: () => [] },
        setTimeout: (fn, ms) => { const t = { fn, at: w.time + ms }; w.timers.push(t); return t; },
        clearTimeout: (t) => { w.timers = w.timers.filter((x) => x !== t); },
        window: {
            innerHeight: 1080,
            addEventListener: (name, fn) => w.listeners.push([name, fn]),
            removeEventListener: (name, fn) => { w.listeners = w.listeners.filter((l) => l[0] !== name || l[1] !== fn); },
        },
    };
    w.pass = (ms) => {
        const end = w.time + ms;
        for (;;) {
            const next = w.timers.filter((t) => t.at <= end).sort((a, b) => a.at - b.at)[0];
            if (!next)
                break;
            w.time = next.at;
            w.timers = w.timers.filter((t) => t !== next);
            next.fn();
        }
        w.time = end;
    };
    const part = (name) => Object.assign(() => null, { part: name });
    w.kit = {
        h: (type, props, ...kids) => ({ type, props: props || {}, kids: kids.flat(9).filter((k) => k !== null && k !== undefined && k !== false) }),
        cls: (...a) => a.filter(Boolean).join(" "),
        names: (all) => { const n = all.length > 3 ? [...all.slice(0, 2), all.length - 2 + " more"] : all; return n.length < 2 ? n.join("") : n.slice(0, -1).join(", ") + " and " + n.at(-1); },
        nameTail: (who) => [who.me && "(you)", who.host && "\u00b7 Host"].filter(Boolean).join(" "),
        model: { gameText: (s) => { (w.read = w.read || []).push(s); return "[STRING_LITERAL:Value=|" + s + "|]"; } },
        use: () => { w.kitUsers = (w.kitUsers || 0) + 1; return () => { w.kitUsers -= 1; }; },
    };
    for (const name of ["Text", "Button", "Panel", "InfoPanel", "SubTitle", "Value"])
        w.kit[name] = part(name);
    w.motion = { enter: (el, kind) => w.moved.push(kind), stop: () => {}, reduced: () => !!w.reduced };
    vm.runInNewContext(source, w.globals);
    w.native = nativeModule();
    w.lane = w.factory(w.kit, w.motion, w.native, Note, Words, tableModule(w.native));
    return w;
}

const { model } = world().lane;

const JO = { id: "h", name: "Jo", team: 1, host: true, connected: true };
const ARI = { id: "a", name: "Ari", team: 2, connected: true };
const BO = { id: "b", name: "Bo", team: 3, connected: true };
const RACE = { session: null, gate: null };

function state(me, live, extra) {
    return Object.assign({ room: { code: "ABC" }, link: { state: "live" }, live: Object.assign({ me, members: [JO, ARI, BO], race: RACE }, live) }, extra);
}

function gate(waiting, extra) {
    return { race: { session: null, gate: Object.assign({ session: { session_type: 1 }, waiting_for: waiting, parts: [], ready: true, can_start_without: [] }, extra) } };
}

const AT = { view: "RaceWeekend", screen: "PreSession", stage: 1, order: null, kept: false, silent: false };
const see = (s, ctx) => plain(model.view(s, Object.assign({}, AT, ctx)));
const words = (v) => [v.title, v.text, v.help].join(" ");
const row = (v, id) => v.players.find((p) => p.id === id).text;

test("nothing is shown without a room, on the race screen, or when the host is alone", () => {
    const alone = state("a", { members: [JO, { ...ARI, connected: false }] });
    for (const [s, ctx] of [[null], [{ room: null, live: null }], [state("h", gate(["a"])), { screen: "Race" }], [state("h", gate(["a"])), { view: "Frontend" }], [{ ...alone, live: { ...alone.live, me: "h" } }]])
        assert.equal(see(s, ctx), null);
    assert.equal(model.button(state("h", { members: [JO] }), AT), null);
    assert.equal(model.choice(state("h", { members: [JO] }), { ...AT, screen: "SessionOptions" }), null);
});

test("before the start the game's button says it all, with who still works when the room knows", () => {
    for (const me of ["h", "a"])
        for (const screen of ["PreSession", "SessionOverview"])
            assert.equal(see(state(me, {}), { screen }), null);
    const sub = (me, live, ctx) => (plain(model.button(state(me, live), { ...AT, ...ctx })) || {}).subLabel;
    assert.equal(sub("h", {}), "Then waits for Ari and Bo");
    assert.equal(sub("a", {}), "Then waits for Jo");
    assert.equal(sub("h", { race: { session: null, gate: null, setup: { a: "ready", b: "working" } } }), "Then waits for Bo");
    assert.equal(sub("h", { race: { session: null, gate: null, setup: { a: "ready", b: "ready" } } }), "Everyone else is ready");
    assert.equal(sub("h", {}, { screen: "SessionOverview" }), undefined, "the overview keeps the game's own Continue");
});

test("the game's Continue carries the message on the overview too, and keeps its own label there", () => {
    const at = { ...AT, screen: "SessionOverview" };
    assert.deepEqual(plain(model.button(state("a", gate(["a"], { ready: false })), at)), { subLabel: "Jo waits for you" });
    assert.deepEqual(plain(model.button(state("h", gate(["a"])), at)), { subLabel: "Waiting for Ari" });
    assert.deepEqual(plain(model.button(state("a", { race: { session: { session_type: 1 }, gate: null } }), at)), { subLabel: "Practice 1 is running, join it now" });
});

test("a guest who pressed start reads it in the button; the column gives help only once it takes long", () => {
    assert.deepEqual(plain(model.button(state("a", {}), { ...AT, kept: true })), { label: "Ready", subLabel: "Waiting for Jo to start", disabled: true });
    const v = see(state("a", {}), { kept: true });
    assert.equal(v.later, true);
    assert.equal(v.said, true);
    assert.match(v.help, /only they can start/);
});

test("the host waits at the start: who, the countdown and what helps", () => {
    const v = see(state("h", gate(["a"], { can_start_without: ["a"] })));
    assert.equal(v.said, true, "the button has the title, so the column doesn't repeat it");
    assert.equal(v.text, "");
    assert.equal(v.countdown, "them");
    assert.deepEqual(v.actions, [], "without.js offers the start without a player");
    assert.match(v.help, /or start without them/);
    assert.equal(row(v, "a"), "Setting up");
    assert.equal(v.players[0].id, "a", "who is waited for comes first");
    assert.equal(v.rest, null);
});

test("missing parts are named, hold the start, and give no countdown", () => {
    const parts = [{ member: "a", car: 7, player_car: 2, part: "front_wing", why: "missing" }];
    const host = see(state("h", gate(["a"], { parts })));
    assert.match(host.text, /Ari's set-up still needs: front wing on car 2\. You can start without Ari 3 minutes after/);
    assert.equal(host.countdown, null);
    assert.deepEqual(host.actions, []);
    assert.match(see(state("a", gate(["a"], { parts, ready: false })), { kept: true }).text, /Your set-up still needs: front wing/);
});

test("the late guest reads that the host waits; a ready one can take it back and be ready again", () => {
    const s = state("a", gate(["a", "b"], { ready: false }));
    assert.deepEqual(plain(model.button(s, AT)), { label: "I'm ready, 1 of 3", subLabel: "Jo waits for you" });
    assert.deepEqual(see(s).actions, []);
    assert.equal(see(state("a", gate(["b"]))).actions[0].id, "unready");
    assert.equal(see(state("a", gate(["a"], { ready: false })), { kept: true }).actions[0].id, "ready", "the game already holds the press, so only the room can hear it again");
    assert.equal(see(s, { screen: "CarSetup" }), null, "nothing over the screens inside the set-up");
});

test("a player who is still on the set-up is named, and the countdown stands", () => {
    const live = gate(["a", "b"], { working: ["a"], can_stop: true });
    const button = (me, l) => plain(model.button(state(me, l), { ...AT, kept: true, left: 0 }));
    assert.deepEqual(button("h", live), { label: "Ready, 1 of 3", subLabel: "Ari is still on the set-up", disabled: true });
    assert.deepEqual(button("b", gate(["a"], { working: ["a"] })), { label: "Ready, 2 of 3", subLabel: "Ari is still on the set-up", ready: false });
    assert.equal(button("h", gate(["a", "b"], { working: ["a", "b"] })).subLabel, "Ari and Bo are still on the set-up");
    assert.equal(see(state("h", live)).countdown, null);
    assert.equal(see(state("h", gate(["a", "b"], { working: [] }))).countdown, "them");
});

test("the host stops the countdown and lets it go on, and the others read who did", () => {
    const at = { ...AT, kept: true };
    const running = state("h", gate(["a"], { can_stop: true }));
    assert.deepEqual(see(running).actions, [{ id: "unready", label: "Stop the countdown" }]);
    assert.equal(plain(model.button(running, at)).ready, undefined, "a second press on the start stops nothing");
    for (const waiting of [["a"], []]) {
        const stopped = state("h", gate(waiting, { stopped: true, can_stop: true }));
        assert.deepEqual(plain(model.button(stopped, at)), { label: "Go on", subLabel: "You stopped the countdown", ready: true });
        assert.deepEqual(see(stopped).actions, [{ id: "ready", label: "Let it go on" }]);
    }
    const guest = state("a", gate(["h"], { stopped: true }));
    assert.deepEqual(plain(model.button(guest, at)), { label: "Ready, 2 of 3", subLabel: "Jo stopped the countdown", ready: false });
    assert.equal(see(guest).title, "Jo stopped the countdown");
    const mark = model.startMark(state("h", gate([], { stopped: true })));
    assert.equal(mark.clear, false, "no start lights while it stands");
});

test("a guest takes its ready back before the host has pressed, where the room can", () => {
    const at = { ...AT, kept: true };
    const button = (race) => plain(model.button(state("a", { race: { session: null, gate: null, ...race } }), at));
    assert.deepEqual(button({ session_ready: true }), { label: "Ready", subLabel: "Waiting for Jo to start", ready: false });
    assert.deepEqual(button({ session_ready: false }), { label: "I'm ready", subLabel: "Tell Jo when your cars are set", ready: true });
    assert.deepEqual(button({ session_ready: null }), { label: "Ready", subLabel: "Waiting for Jo to start", disabled: true }, "an older module");
    assert.equal(see(state("a", { race: { session: null, gate: null, session_ready: false } }), { kept: true }), null);
});

test("a guest who presses the start before the host, when the room says nothing of a session yet", () => {
    const first = state("a", { race: null });
    assert.deepEqual(plain(model.button(first, { ...AT, kept: true })), { label: "Ready", subLabel: "Waiting for Jo to start", disabled: true });
    for (const at of [{ kept: true }, { kept: true, waitedMs: 3600000 }, { kept: false }])
        assert.doesNotThrow(() => see(first, at));
});

test("a guest who comes in the middle of a session can go in; one behind is told how to catch up", () => {
    const running = state("a", { race: { session: { session_type: 1 }, gate: null } });
    assert.equal(see(running).silent, true);
    assert.deepEqual(plain(model.button(running, AT)), { subLabel: "Join it now, it already runs" });
    assert.equal(see(running, { kept: true }).later, true);
    const later = state("a", { race: { session: { session_type: 5 }, gate: null } });
    const v = see(later);
    assert.equal(v.title, "Jo is in Qualifying 1");
    assert.equal(v.said, true, "the button names the host's session");
    assert.match(v.text, /Simulate Practice 1, Practice 2, Practice 3 to catch up/);
    assert.equal(see(running, { stage: 2 }), null, "the host's last session says nothing about the next one");
    assert.equal(see(state("a", { race: { session: { session_type: 1 }, gate: null, in_session: false } })), null);
});

test("a session is understood as the game's number, its short code or its name", () => {
    assert.equal(model.stageOf({ session_type: 9 }), 9);
    assert.equal(model.stageOf("P3"), 4);
    assert.equal(model.stageOf("Practice 1"), 1);
    assert.equal(model.stageOf("Race"), 9);
    assert.equal(model.stageOf("warm-up"), null);
    assert.equal(model.stageOf(null), null);
});

test("sprint stages are compared by the weekend's order, not by number", () => {
    const order = [0, 1, 17, 14, 15, 16, 13, 12, 5, 6, 7, 8, 9, 10];
    assert.ok(model.compare(order, 12, 5) < 0);
    assert.deepEqual(plain(model.between(order, 14, 5)), [14, 15, 16, 12]);
    assert.equal(model.compare(order, 4, 5), null);
});

test("the choice to manage or simulate gets one line, and none when there is nobody to share it with", () => {
    const at = { ...AT, screen: "SessionOptions" };
    assert.match(model.choice(state("h", {}), at), /skipped for everyone/);
    assert.equal(model.choice(state("a", {}), { ...at, led: true }), null, "module options has the page for a guest");
    assert.equal(model.choice(state("h", {}), AT), null);
    assert.equal(model.choice(state("h", { paused: { member: "b", name: "Bo" } }), at), null);
});

test("a guest whose page is the game's own reads what to press, unless simulating is the way on", () => {
    const at = { ...AT, screen: "SessionOptions" };
    const runs = (stage) => ({ race: { session: { session_type: stage }, in_session: true, gate: null } });
    assert.equal(model.choice(state("a", {}), at), "Press Manage session, not Simulate, to race with Jo.");
    assert.equal(model.choice(state("a", runs(1)), at), "Practice 1 already runs. Press Manage session, not Simulate, to join it.");
    assert.equal(model.choice(state("a", runs(2)), at), null, "the host is further on");
    assert.equal(model.choice(state("a", { not_live: "x" }), at), null);
    assert.equal(model.choice(state("a", { members: [JO, { ...ARI, spectator: true }, BO] }), at), null);
});

test("what the room link explains is left to it: nothing of ours, and no word in the button", () => {
    const old = { ...ARI, live: { missing: [], capabilities: { game: "ok", "race.read": "ok", "race.control": "ok" } } };
    const told = [{ host_left: true }, { paused: { member: "b", name: "Bo" } }, { not_live: "the host's game hasn't started" },
        { not_live: "the host is through with practice 1. Simulate it" }, { members: [JO, old, BO] }];
    for (const live of told)
        assert.equal(see(state("a", live)), null);
    const ok = { missing: [], capabilities: { "race.read": "ok", "race.control": "ok", "race.puppet": "ok" } };
    assert.equal(model.cannotRace({ live: ok }), false);
    assert.equal(model.cannotRace({ live: { missing: ["race.puppet"] } }), true);
    assert.equal(plain(model.button(state("h", { members: [JO, old] }), AT)).subLabel, "Ari can't play live");
});

test("while a session start is open it is shown, and a pause is named with it", () => {
    const p = { ...gate(["b"], { can_start_without: ["b"] }), paused: { member: "a", name: "Ari" } };
    const v = see(state("h", p));
    assert.equal(v.kind, "gate");
    assert.match(v.text, /Ari's game can't do something/);
    assert.equal(v.explains, true);
    assert.equal(see(state("b", p)).explains, true);
    assert.equal(see(state("a", p)), null, "whose game it is hears it from the room link");
});

test("the flag for the room link is up only while we explain one of its events", () => {
    const w = run(state("a", {}));
    const flag = w.lane.band;
    const heard = [];
    flag.watch((on) => heard.push(on));
    flag.watch(() => { throw new Error("someone else's fault"); });
    assert.equal(flag.up, false);
    w.set(state("a", { race: { session: { session_type: 5 }, gate: null } }));
    assert.equal(flag.up, true);
    w.set(state("a", { host_left: true }));
    assert.equal(flag.up, false);
    w.set(state("a", { race: { session: { session_type: 5 }, gate: null } }));
    w.stop();
    assert.deepEqual(heard, [true, false, true, false]);
});

test("a silent launcher, a closed room and a blocked game are the room link's to say", () => {
    const g = gate(["b"]);
    assert.equal(see(state("a", g), { silent: true }), null);
    assert.equal(see(state("a", g, { link: { state: "closed", why: "the host closed it" } })), null);
    assert.equal(see(state("a", { ...g, members: [JO, { ...ARI, blocked: "x" }, BO] })), null);
    assert.ok(see(state("a", g, { link: { state: "connecting" } })), "a short reconnect doesn't blink");
});

test("someone who only watches is never told to press, set up or simulate", () => {
    const members = [JO, { ...ARI, spectator: true }, BO];
    const running = (type) => ({ members, race: { session: { session_type: type }, gate: null } });
    for (const live of [{ members, ...gate(["b"]) }, running(1), running(5)])
        for (const screen of ["PreSession", "SessionOverview"]) {
            const v = see(state("a", live), { screen });
            assert.match(v.text, /^You're watching/);
            assert.doesNotMatch(words(v), /press|simulate|set up/i);
            assert.deepEqual(v.actions, []);
        }
});

test("every wait has a name and says what helps when it takes long", () => {
    for (const [s, ctx] of [[state("a", {}), { kept: true }], [state("h", gate(["a"]))], [state("a", gate(["b"]))], [state("a", gate(["a"], { ready: false }))]]) {
        const v = see(s, ctx);
        assert.match(v.title, /wait/i);
        assert.ok(v.help);
        assert.doesNotMatch(words(v), /undefined|null|versus|\.\./);
    }
});

test("the lights go on once: when the last player is ready or the held session begins, never for a dropped start", () => {
    const mark = (live) => model.startMark(state("a", live));
    const waits = mark(gate(["a"]));
    const clear = mark(gate([]));
    const runs = mark({ race: { session: { session_type: 1 }, gate: null } });
    assert.equal(model.lightsFor(waits, clear), 1);
    assert.equal(model.lightsFor(waits, runs), 1);
    assert.equal(model.lightsFor(clear, runs), null);
    assert.equal(model.lightsFor(waits, mark({})), null);
    assert.equal(model.lightsFor(null, clear), null, "not for a page that opens in the middle");
});

test("the start button gets our words only while there are some and the set-up is open, and is the game's own again afterwards", async () => {
    const w = run(state("a", gate(["b"])));
    await new Promise((r) => setTimeout(r, 0));
    const b = new w.Button();
    const props = { label: "Start", subLabel: "Bahrain" };
    const ours = b.render(props, {});
    assert.equal(ours.subLabel, "[STRING_LITERAL:Value=|Waiting for Bo|]");
    assert.equal(ours.rootClassName, "f1m-wait-continue");
    assert.ok(w.read.includes("Waiting for Bo"), "the kit sees the letters and loads their font");
    assert.equal(props.subLabel, "Bahrain");
    w.screen.weekend = "Race";
    assert.equal(b.render(props, {}).subLabel, "Bahrain");
    assert.ok(!b.render(props, {}).rootClassName, "the game's own text keeps the game's own look");
    w.stop();
    assert.equal(w.Button.prototype.render, w.stockRender);
});

function run(first, opts) {
    const w = world();
    const o = Object.assign({ view: "RaceWeekend", screen: "PreSession" }, opts);
    w.reduced = o.reduced;
    let now = first;
    let watcher = null;
    let onScreen = null;
    w.mounted = [];
    w.sent = [];
    w.handles = 0;
    const handle = () => { w.handles += 1; return { remove() { w.handles -= 1; } }; };
    class Button { constructor(props) { this.props = props; } onSelect() { this.props.onSelect(); } render(props) { return props; } forceUpdate() {} }
    const vnode = (type, attributes, ...children) => ({ nodeName: type, attributes: attributes || {}, children });
    const screenClass = (box) => class { render() { return vnode("div", {}, vnode("div", { className: box }, "stock")); } forceUpdate() { w.draws += 1; } };
    w.draws = 0;
    w.screens = { setup: screenClass("PreSessionView_infoPanel"), overview: screenClass("SessionOverviewContent_right") };
    w.columns = [];
    w.settle = () => new Promise((r) => setTimeout(r, 5));
    w.screenOf = (place) => { const box = new w.screens[place]().render({}, {}).children[0]; return { kids: box.children }; };
    w.column = () => {
        const place = ["setup", "overview"].find((p) => w.screenOf(p).kids.length > 1);
        const made = w.screenOf(place).kids[1];
        const c = new made.nodeName(made.attributes);
        c.setState = (next) => { w.draws += 1; Object.assign(c.state, next); };
        w.columns.push(c);
        return c.render(c.props, c.state);
    };
    // The game's toast service and the component that shows it: one at a time, the next one after it.
    w.toasts = [];
    w.shown = [];
    w.queue = [];
    class NotificationContainer {
        constructor() { this.state = { notifications: w.shown }; }
        showNextNotification() { w.shown.pop(); if (w.queue.length) w.shown.push(w.queue.shift()); this.render({}, this.state); }
        render() { return null; }
        forceUpdate() {}
    }
    const service = { show: (title, status, icon, _sound, description, options) => {
        const n = { title, status, icon, description, options };
        w.toasts.push(n);
        if (w.shown.length) w.queue.push(n); else w.shown.push(n);
        w.toastBox.render({}, w.toastBox.state);
    } };
    w.toastBox = new NotificationContainer();
    w.service = service;
    w.Button = Button;
    w.stockRender = Button.prototype.render;
    const std = {
        h: vnode, log: { warn: (...a) => assert.fail(a.join(" ")) },
        preact: { Component: class { constructor(props) { this.props = props; } } },
        screen: (w.screen = { view: o.view, weekend: o.screen }),
        gate: { kept: !!o.kept, onStartPressed: (fn) => { w.pressed = fn; return handle(); } },
        events: { on: (_n, fn) => { onScreen = fn; return handle(); } },
        game: { data: { get: (_c, p) => (p === "currentStage" ? o.stage || 1 : null), watch: handle }, require: (id) => Promise.resolve(/Navigation/.test(id) ? { onChange: { add: (fn) => { w.nav = fn; }, remove: (fn) => { if (w.nav === fn) w.nav = null; } } }
            : /Screens/.test(id) ? { ScreenID: { 0: "PreSession", 1: "Practice", 2: "Race" } } : /PreSessionView/.test(id) ? { PreSessionView: focusable(w.screens.setup, vnode) } : /SessionOverviewContent/.test(id) ? { SessionOverviewContent: w.screens.overview } : /NotificationsService/.test(id) ? service : /NotificationsContainer/.test(id) ? { NotificationContainer } : { _ContinueButton: Button }) },
        ui: {
            mount: (place, type, props, options) => {
                const m = { place, type, props, options };
                w.mounted.push(m);
                return { update: (p) => { m.props = Object.assign({}, m.props, p); }, remove: () => { w.mounted = w.mounted.filter((x) => x !== m); } };
            },
        },
    };
    const store = { get: () => now, watch: (sel, fn) => { watcher = () => fn(sel(now)); return () => { watcher = null; }; }, gateLeft: () => 30 };
    const act = { ready: (a) => { w.sent.push(["ready", a]); return Promise.resolve(w.answer || { ok: true }); }, advance: (a) => { w.sent.push(["advance", a]); return Promise.resolve({ ok: true }); } };
    w.std = std;
    w.act = act;
    w.store = store;
    w.set = (s) => { now = s; if (watcher) watcher(); };
    w.go = (screen) => { std.screen.weekend = screen; onScreen(); };
    w.stop = w.lane.mount(std, store, act);
    w.watching = () => !!watcher;
    return w;
}

function find(tree, test_, out = []) {
    if (tree && tree.kids) {
        if (test_(tree))
            out.push(tree);
        tree.kids.forEach((k) => find(k, test_, out));
    }
    return out;
}

const text = (tree) => find(tree, (n) => typeof n.type === "function" && n.type.part).flatMap((n) => [n.props.title, n.props.text, n.props.label, n.props.value, ...n.kids]).filter((x) => typeof x === "string").join(" | ");

test("the parts stand inside the game's own column: rows under the session's details, a panel on the set-up screen", async () => {
    const w = run(state("h", gate(["a"], { can_start_without: ["a"] })));
    await w.settle();
    const setup = w.screenOf("setup");
    assert.equal(setup.kids.length, 2);
    assert.equal(setup.kids[0], "stock", "the game's own panel stays first and as it was");
    const tree = w.column();
    assert.equal(find(tree, (n) => n.type.part === "InfoPanel")[0].props.title, "Players");
    assert.equal(find(tree, (n) => n.type.part === "Value").length, 3);
    assert.deepEqual(find(tree, (n) => n.type.part === "Value").map((n) => n.props.label).sort(), ["Ari", "Bo", "Jo (you) \u00b7 Host"]);
    assert.equal(w.screenOf("overview").kids.length, 1);
    w.go("SessionOverview");
    assert.equal(w.screenOf("setup").kids.length, 1);
    assert.equal(w.screenOf("overview").kids.length, 2);
    assert.equal(find(w.column(), (n) => n.type.part === "SubTitle")[0].props.text, "Players");
    assert.equal(find(w.column(), (n) => n.type.part === "InfoPanel").length, 0);
    w.stop();
    assert.equal(w.screenOf("overview").kids.length, 1);
});

test("while nothing changes there is no timer but the one for help and the look at the kept start, and nothing is drawn again", async () => {
    const w = run(state("a", {}));
    await w.settle();
    w.std.gate.kept = true;
    w.pressed();
    assert.equal(w.screenOf("setup").kids.length, 1, "the button says it");
    assert.equal(w.timers.length, 2);
    const before = w.draws;
    for (let i = 0; i < 50; i++)
        w.set(state("a", {}));
    w.pass(59000);
    assert.equal(w.draws, before);
    w.pass(2000);
    assert.equal(w.screenOf("setup").kids.length, 2);
    assert.match(text(w.column()), /only they can start/);
    assert.equal(w.timers.length, 1, "after the help came only the kept start is looked at");
    w.std.gate.kept = false;
    w.pass(1100);
    assert.equal(w.timers.length, 0, "without it nothing runs any more");
    w.stop();
});

test("the countdown is drawn with the panel and moves once a second on its own", async () => {
    const w = run(state("h", gate(["a"])));
    await w.settle();
    let left = 30;
    w.store.gateLeft = () => left;
    const [made] = find(w.column(), (n) => n.props.key === "clock");
    const c = new made.type(made.props);
    let drawn = 0;
    c.setState = () => { drawn += 1; };
    c.componentDidMount();
    assert.deepEqual(c.render().kids, ["Starts without them in 30 s"]);
    left = 28;
    w.pass(2000);
    assert.equal(drawn, 3);
    assert.deepEqual(c.render().kids, ["Starts without them in 28 s"]);
    c.componentWillUnmount();
    w.pass(5000);
    assert.equal(drawn, 3);
    w.stop();
    assert.equal(w.timers.length, 0);
});

test("without room in the column the players go and the rest stays", async () => {
    const w = run(state("h", gate(["a"], { can_start_without: ["a"] })));
    await w.settle();
    w.column();
    const c = w.columns.at(-1);
    c.base = { getBoundingClientRect: () => ({ bottom: 1070 }) };
    c.componentDidUpdate();
    const tree = c.render(c.props, c.state);
    assert.equal(find(tree, (n) => n.type.part === "Value").length, 0);
    assert.equal(find(tree, (n) => n.props.key === "clock").length, 1);
    w.stop();
});

test("only the start lights have an animation of our own, and it ends", () => {
    assert.doesNotMatch(css, /infinite|transition|display: grid|var\([^)]*,/);
    assert.ok(css.split("\n").filter((l) => /border-radius/.test(l)).every((l) => l.startsWith(".f1m-lights-")), "only the lamps are round");
    const animated = css.split("\n").filter((l) => /animation/.test(l));
    assert.ok(animated.length && animated.every((l) => l.startsWith(".f1m-lights")));
});

test("the lights are taken away after 1.5 s, or at once by any key, and never catch the mouse", () => {
    const w = run(state("a", gate(["a"])));
    w.set(state("a", gate([])));
    const lights = () => w.mounted.filter((m) => m.props.stage);
    assert.equal(lights().length, 1);
    assert.equal(w.mounted.length, 1);
    w.set(state("a", gate(["b"])));
    assert.equal(lights().length, 0, "somebody is not ready after all");
    w.set(state("a", gate([])));
    w.pass(1500);
    assert.equal(lights().length, 0);
    assert.equal(w.listeners.length, 0);
    w.set(state("a", gate(["b"])));
    w.set(state("a", gate([])));
    w.listeners.find((l) => l[0] === "keydown")[1]();
    assert.equal(lights().length, 0);
    assert.match(css, /\.f1m-lights \{[^}]*pointer-events: none/);
    w.stop();
});

test("a launcher that misses a single answer changes nothing, one that stays silent takes ours away", async () => {
    const g = gate(["b"]);
    const quiet = state("a", g, { error: "The launcher isn't answering. Keep it open while you play in a room." });
    const w = run(state("a", g));
    await w.settle();
    w.set(quiet);
    w.pass(3000);
    assert.equal(w.screenOf("setup").kids.length, 2);
    w.set(state("a", g));
    w.pass(10000);
    w.set(quiet);
    w.pass(6000);
    assert.equal(w.screenOf("setup").kids.length, 1);
    w.set(state("a", g));
    assert.equal(w.screenOf("setup").kids.length, 2);
    w.stop();
});

test("buttons send the room's action, and a refusal is shown", async () => {
    const w = run(state("a", gate(["b"])));
    await w.settle();
    const press = () => find(w.column(), (x) => x.type.part === "Button")[0].props.onSelect();
    w.answer = { ok: false, reason: "the room is not connected" };
    press();
    assert.deepEqual(plain(w.sent[0]), ["ready", { ready: false }]);
    await w.settle();
    assert.match(text(w.column()), /The room is not connected\./);
    w.stop();
});

test("leaving takes everything away: our parts, the lights, timers, listeners and every wrap", async () => {
    const w = run(state("a", gate(["a"])));
    await w.settle();
    assert.notEqual(w.Button.prototype.render, w.stockRender);
    w.set(state("a", gate([])));
    w.stop();
    assert.equal(w.mounted.length + w.timers.length + w.listeners.length + w.handles + w.kitUsers, 0);
    assert.equal(w.watching(), false);
    assert.equal(w.Button.prototype.render, w.stockRender);
    assert.deepEqual(plain(w.native.wrapped()), []);
    w.stop();
    assert.equal(w.kitUsers, 0);
});

test("the choice line is there only on the screen with the choice", () => {
    const w = run(state("h", {}));
    assert.equal(w.mounted.length, 0);
    w.go("SessionOptions");
    assert.equal(w.mounted.length, 1);
    w.go("PreSession");
    assert.equal(w.mounted.length, 0);
    w.go("SessionOptions");
    w.stop();
    assert.equal(w.mounted.length, 0);
    const menu = run(state("a", {}), { view: "Frontend" });
    assert.equal(menu.handles + menu.mounted.length + (menu.kitUsers || 0), 0);
    menu.stop();
});

test("nothing of ours is left once the session runs, whatever the room says", async () => {
    const running = { race: { session: { session_type: 5 }, gate: null } };
    for (const live of [running, { ...running, host_left: true }, { ...running, not_live: "the session stands still" }, gate(["b"])]) {
        for (const screen of ["Race", "Practice", "CarSetup", "PitOptions", "StrategyViewEditor", "DataView", "Replay", "SessionOverviewCircuitInfo", "RaceIntroLightsOut"]) {
            assert.equal(see(state("a", live), { screen }), null, screen);
            assert.equal(model.button(state("a", live), { ...AT, screen }), null, screen);
        }
        assert.equal(see(state("a", live), { raceView: true }), null);
    }
    const w = run(state("a", gate(["b"])));
    await w.settle();
    w.nav({ screenID: 1 });
    assert.equal(w.screenOf("setup").kids.length, 1, "gone with the game's own screen change, before the core notices it");
    w.nav({ screenID: 0 });
    assert.equal(w.screenOf("setup").kids.length, 2);
    w.stop();
    assert.equal(w.nav, null);
});

test("a full room keeps it short: the waited for are listed, the rest is a number", () => {
    const many = Array.from({ length: 10 }, (_, i) => ({ id: "p" + i, name: "Player " + i, team: i + 1, host: i === 0, connected: true }));
    const s = state("p0", Object.assign({ members: many }, gate(["p8", "p9"])));
    const over = see(s, { screen: "SessionOverview", stage: 9 });
    assert.deepEqual(over.players.map((p) => p.id), ["p8", "p9", "p0"]);
    assert.deepEqual(over.rest, { count: 7, ready: 7 });
    assert.equal(see(s).players.length, 2);
    assert.equal(see(s, { screen: "SessionOverview", stage: 14 }).players.length, 1, "qualifying has more rows of its own");
});

test("the toast is only for the player the room waits for, on a page without Continue, and says what to do", () => {
    const at = (screen, more) => Object.assign({}, AT, { screen }, more);
    const late = state("a", gate(["a"], { ready: false }));
    const say = plain(model.reminder(late, at("CarSetup")));
    assert.equal(say.title, "The room is waiting for you");
    assert.match(say.text, /go back and press the start button/);
    assert.match(model.reminder(late, at("CarSetup", { kept: true })).text, /press I'm ready/);
    const parts = [{ member: "a", car: 7, player_car: 2, part: "front_wing", why: "missing" }];
    assert.match(model.reminder(state("a", gate(["a"], { ready: false, parts })), at("Warehouse")).text, /front wing on car 2/);
    for (const screen of ["PreSession", "SessionOverview", "SessionOptions", "Race", "Practice", "SessionResults"])
        assert.equal(model.reminder(late, at(screen)), null, screen);
    assert.equal(model.reminder(late, at("CarSetup", { raceView: true })), null);
    assert.equal(model.reminder(late, at("CarSetup", { silent: true })), null);
    assert.equal(model.reminder(state("h", gate(["a"])), at("CarSetup")), null, "not the host");
    assert.equal(model.reminder(state("b", gate(["a"])), at("CarSetup")), null, "not a player who is ready");
    assert.equal(model.reminder(state("a", { members: [JO, { ...ARI, spectator: true }, BO], ...gate(["b"]) }), at("CarSetup")), null);
    assert.equal(model.reminder(state("a", {}), at("CarSetup")), null, "not before the host starts");
});

test("the toast comes once at the start and once more after a minute, then no more until the next start", async () => {
    const w = run(state("a", {}), { screen: "CarSetup" });
    await w.settle();
    const late = state("a", gate(["a"], { ready: false }));
    assert.equal(w.toasts.length, 0);
    w.set(late);
    assert.equal(w.toasts.length, 1);
    w.set(state("a", gate(["a", "b"], { ready: false })));
    w.go("StrategyViewEditor");
    w.pass(59000);
    assert.equal(w.toasts.length, 1);
    w.toastBox.showNextNotification();
    w.pass(2000);
    assert.equal(w.toasts.length, 2);
    w.pass(3600000);
    assert.equal(w.toasts.length, 2);
    w.set(state("a", {}));
    w.set(late);
    assert.equal(w.toasts.length, 3, "a new start is a new wait");
    w.stop();
    assert.equal(w.timers.length, 0);
});

test("a start that was open before the toast service was there is still told once", async () => {
    const w = run(state("a", gate(["a"], { ready: false })), { screen: "CarSetup" });
    assert.equal(w.toasts.length, 0);
    await w.settle();
    assert.equal(w.toasts.length, 1);
    w.stop();
});

test("where Continue says it there is no toast, and going back to it takes the toast away", async () => {
    const w = run(state("a", gate(["a"], { ready: false })));
    await w.settle();
    w.pass(120000);
    assert.equal(w.toasts.length, 0);
    w.set(state("a", {}));
    w.go("CarSetup");
    w.set(state("a", gate(["a"], { ready: false })));
    assert.equal(w.shown.length, 1);
    w.go("PreSession");
    assert.equal(w.shown.length, 0);
    w.stop();
});

test("the toast goes when the player is ready, the start is cancelled or we leave, and nobody else's goes with it", async () => {
    const late = state("a", gate(["a"], { ready: false }));
    for (const end of [(w) => w.set(state("a", gate(["b"]))), (w) => w.set(state("a", {})), (w) => w.stop()]) {
        const w = run(state("a", {}), { screen: "CarSetup" });
        await w.settle();
        w.toastBox.render({}, w.toastBox.state);
        w.set(late);
        assert.equal(w.shown.length, 1);
        end(w);
        assert.equal(w.shown.length, 0);
        w.stop();
    }
    const w = run(state("a", {}), { screen: "CarSetup" });
    await w.settle();
    w.service.show("Another one", 1, "", undefined, { description: "x" });
    w.set(late);
    assert.equal(w.queue.length, 1);
    w.set(state("a", {}));
    assert.deepEqual(w.shown.map((n) => n.title), ["Another one"]);
    w.toastBox.showNextNotification();
    await w.settle();
    assert.equal(w.shown.length, 0, "ours is skipped when its turn comes too late");
    w.stop();
});

test("a guest takes ready back and gives it again with the game's start button", async () => {
    const w = run(state("a", gate(["b"])));
    await w.settle();
    let stock = 0;
    const b = new w.Button({ onSelect: () => { stock += 1; } });
    const drawn = () => b.render(b.props, {});
    assert.deepEqual([drawn().label, drawn().subLabel], ["[STRING_LITERAL:Value=|Ready, 2 of 3|]", "[STRING_LITERAL:Value=|Waiting for Bo|]"]);
    b.onSelect();
    await w.settle();
    w.std.gate.kept = true;
    w.set(state("a", gate(["a", "b"], { ready: false })));
    assert.deepEqual([drawn().label, drawn().subLabel], ["[STRING_LITERAL:Value=|I'm ready, 1 of 3|]", "[STRING_LITERAL:Value=|Jo waits for you|]"]);
    w.answer = { ok: false, reason: "The room is busy." };
    b.onSelect();
    await w.settle();
    assert.deepEqual(plain(w.sent), [["ready", { ready: false }], ["ready", { ready: true }]]);
    assert.equal(drawn().subLabel, "[STRING_LITERAL:Value=|The room is busy.|]");
    w.pass(7000);
    assert.equal(drawn().subLabel, "[STRING_LITERAL:Value=|Jo waits for you|]");
    assert.equal(stock, 0);
    w.set(state("a", {}, { live: null }));
    b.onSelect();
    assert.equal(stock, 1, "without the room's words the press is the game's");
    w.stop();
    b.onSelect();
    assert.deepEqual([stock, Object.hasOwn(b, "onSelect")], [2, false]);
});

test("the start is the game's own press for the host, for a guest who hasn't pressed yet and with parts missing", () => {
    const part = { parts: [{ member: "a", car: 1, part: "engine", why: "missing" }], ready: false };
    const press = (me, live, ctx) => (model.button(state(me, live), { ...AT, ...ctx }) || {}).ready;
    assert.equal(press("h", gate(["a"]), { kept: true }), undefined);
    assert.equal(press("a", gate(["a"], { ready: false })), undefined);
    assert.equal(press("a", gate(["a"], part), { kept: true }), undefined);
    assert.equal(press("a", gate(["a"], { ready: false }), { kept: true }), true);
});

test("the host sees when the session starts by itself, unless a car misses a part", () => {
    const sub = (me, live, left) => model.button(state(me, live), { ...AT, kept: true, left }).subLabel;
    assert.equal(sub("h", gate(["a"]), 23), "Waiting for Ari, starts in 23 s");
    assert.equal(sub("h", gate(["a"]), 0), "Waiting for Ari");
    assert.equal(sub("a", gate(["b"]), 23), "Waiting for Bo", "a guest's launcher doesn't know");
    assert.equal(sub("h", gate(["a"], { parts: [{ member: "a", car: 1, part: "engine", why: "missing" }] }), 23), "Waiting for Ari");
});

// What a room with the new module says; a member's `step` and `career` come from its own page and game.
const HOST = (more) => ({ members: [{ ...JO, ...more }, ARI] });
const NEW = { session: null, gate: null, in_session: false, follow: null, choice: null, setup: { a: "working" }, session_ready: null };
const NEW_OPEN = { ...NEW, session_ready: undefined };
const word = (me, live, ctx) => plain(model.button(model.pickState(state(me, live)), { ...AT, ...ctx }));

test("the host is on the session options and the guest still sets up: a press counts, and the button says what he waits for", () => {
    const at = { stage: 5 };
    const open = { ...HOST({ step: "options" }), race: { ...NEW, session_ready: false } };
    assert.deepEqual(word("a", open, at), { label: "I'm ready, 0 of 2", subLabel: "Jo is choosing the session" });
    assert.deepEqual(word("a", { ...open, race: { ...open.race, session_ready: true } }, { ...at, kept: true }),
        { label: "Ready, 1 of 2", subLabel: "Jo is choosing the session", ready: false });
    assert.deepEqual(word("a", { ...open, race: NEW }, at), { label: "Waiting for Jo", subLabel: "Choosing: manage or simulate", disabled: true });
    const { session_ready: _gone, ...missing } = NEW;
    assert.deepEqual(word("a", { ...open, race: missing }, at), { label: "I'm ready, 0 of 2", subLabel: "Jo is choosing the session" }, "a room that doesn't say when a press counts locks nothing");
    assert.deepEqual(word("a", { ...open, race: missing }, { ...at, kept: true }), { label: "Ready, 1 of 2", subLabel: "Jo is choosing the session", disabled: true });
});

test("an older room names no activity, only who it waits for", () => {
    const race = { session: null, gate: null, setup: { a: "working" } };
    assert.deepEqual(word("a", { race }), { label: "I'm ready, 0 of 3", subLabel: "Then waits for Jo" });
    assert.deepEqual(word("a", { race: null }), { label: "I'm ready", subLabel: "Then waits for Jo" });
    assert.deepEqual(word("a", { race: null }, { kept: true }), { label: "Ready", subLabel: "Waiting for Jo to start", disabled: true });
});

test("the host presses I'm ready too, and alone in the room the button is the game's own", () => {
    const two = (more) => ({ members: [JO, { ...ARI, ...more }], race: NEW });
    assert.deepEqual(word("h", two({ step: "setup" })), { label: "I'm ready, 0 of 2", subLabel: "Ari is setting up" });
    assert.deepEqual(word("h", two({ career: "loading", step: "setup" })), { label: "I'm ready, 0 of 2", subLabel: "Ari is loading your career" });
    assert.deepEqual(word("h", { ...two({}), ...gate(["a"]), members: [JO, { ...ARI, step: "results" }] }, { left: 30, kept: true }),
        { label: "Ready, 1 of 2", subLabel: "Ari is on the results, starts in 30 s", disabled: true });
    assert.equal(word("h", { members: [JO, { ...ARI, connected: false }], race: NEW }), null);
});

test("while the host's career comes by itself the guest's button is locked, and nothing tells him to simulate", () => {
    const follow = (step, to) => ({ ...HOST({ step: "results" }), race: { ...NEW, follow: { from: 5, to, by: "h", step } } });
    for (const screen of ["PreSession", "SessionOverview"]) {
        assert.deepEqual(word("a", follow("host", null), { screen, stage: 5 }), { label: "Waiting for Jo", subLabel: "Jo is on the results", disabled: true });
        assert.deepEqual(word("a", follow("loading", 6), { screen, stage: 5 }), { label: "Loading Jo's career", subLabel: "Next is Qualifying 2", disabled: true });
    }
    const ahead = { ...follow("loading", 5), race: { session: { session_type: 5 }, in_session: true, gate: null, follow: { from: 1, to: 5, by: "h", step: "loading" } } };
    assert.doesNotMatch(words(see(state("a", ahead))), /simulat/i);
    const old = { not_live: "taking the career", not_live_kind: "importing" };
    assert.deepEqual(word("a", { ...old, race: NEW }), { subLabel: "Loading Jo's career" }, "module loadlock has the lock and its time limit");
});

test("a session further on, a game that can't play live and a lost host are said on the button", () => {
    const later = { race: { session: { session_type: 5 }, gate: null } };
    assert.deepEqual(word("a", later), { subLabel: "Jo is in Qualifying 1" }, "without a word on the career the way on stays open");
    assert.deepEqual(word("a", later, { kept: true }), { label: "Waiting for Jo", subLabel: "Jo is in Qualifying 1", disabled: true });
    assert.equal(word("a", { members: [JO, { ...ARI, live: { missing: ["race.puppet"] } }] }).subLabel, "Your game can't play live");
    assert.deepEqual(word("a", { host_left: true }), { label: "I'm ready", subLabel: "Jo is away" });
    assert.deepEqual(word("a", { host_left: true }, { kept: true }), { label: "Ready", subLabel: "Jo is away", disabled: true });
    const alone = state("a", { host_left: true }, { notices: [{ kind: "host", text: "Continue works for you alone" }] });
    assert.equal(model.button(model.pickState(alone), AT), null);
    assert.deepEqual(word("a", { not_live: "x", not_live_kind: "grid" }), { subLabel: "Not live yet" });
});

test("everyone is ready: the pressed button says what starts and takes no press", () => {
    assert.deepEqual(word("a", gate([]), { kept: true, stage: 5, starting: true }), { label: "Starting Qualifying 1", subLabel: "Everyone is ready", disabled: true });
    assert.equal(word("a", gate([])), null, "a player the host didn't wait for can still press");
    assert.equal(word("a", gate([]), { screen: "SessionOverview", starting: true }), null, "the overview only leads to the set-up");
});

test("from the guest's Start Race to the race itself the button always says what it waits for, and no press is lost on it", async () => {
    const w = run(state("a", { members: [JO, ARI], race: NEW_OPEN }), { stage: 9 });
    await w.settle();
    let stock = 0;
    const b = new w.Button({ label: "Start Race", subLabel: "Bahrain", onSelect: () => { stock += 1; w.std.gate.kept = true; w.pressed(); } });
    const says = () => { const p = b.render(b.props, {}); return [p.label, p.subLabel, !!p.disabled].map((t) => String(t).replace(/^\[STRING_LITERAL:Value=\|(.*)\|\]$/, "$1")); };
    const room = (race) => w.set(state("a", { members: [JO, ARI], race: { ...NEW_OPEN, setup: { a: "ready" }, ...race } }));
    const starting = ["Starting the race", "Everyone is ready", "true"];
    assert.deepEqual(says(), ["I'm ready, 0 of 2", "Then waits for Jo", "false"]);
    b.onSelect();
    assert.equal(stock, 1);
    assert.deepEqual(says(), ["Ready, 1 of 2", "Waiting for Jo to start", "true"], "at once, before the room answers");
    w.pass(24000);
    room({});
    assert.deepEqual(says(), ["Ready, 1 of 2", "Waiting for Jo to start", "true"]);

    const clear = { session: { session_type: 9 }, waiting_for: [], parts: [], ready: true, can_start_without: [] };
    room({ gate: clear });
    assert.deepEqual(says(), starting, "the host pressed");
    w.std.gate.kept = false;
    room({ gate: { ...clear } });
    assert.deepEqual(says(), starting, "the game took its press");
    room({});
    w.pass(26000);
    assert.deepEqual(says(), starting, "the room's start is through, and the race isn't there yet");
    room({ session: { session_type: 9 }, in_session: true });
    w.pass(13000);
    assert.deepEqual(says(), starting, "the host's race runs, and this game goes in");
    b.onSelect();
    assert.equal(stock, 1);
    w.screen.weekend = "Race";
    assert.equal(b.render(b.props, {}).label, "Start Race", "the race is there");
    w.stop();
});

test("a guest whose race already loads or stands before its lights has no start to press", () => {
    const race = { ...NEW_OPEN, scene: { stage: 9, step: "starting" } };
    for (const step of ["starting", "waiting"])
        assert.deepEqual(word("a", { members: [JO, ARI], race: { ...race, scene: { stage: 9, step } } }, { stage: 9 }), { label: "Starting the race", subLabel: "Everyone is ready", disabled: true });
    assert.equal(word("a", { members: [JO, ARI], race: { ...race, scene: null } }, { stage: 9 }).label, "I'm ready, 0 of 2");
});

test("a start the room throws away opens the button again, although nothing in the room changes", async () => {
    const lives = { waits: NEW_OPEN, runs: { ...NEW_OPEN, session: { session_type: 9 }, in_session: true }, further: { ...NEW_OPEN, session: { session_type: 9 } } };
    for (const [name, race] of Object.entries(lives)) {
        const w = run(state("a", { members: [JO, ARI], race }), { stage: name === "further" ? 5 : 9 });
        await w.settle();
        let stock = 0;
        const b = new w.Button({ label: "Start", subLabel: "Bahrain", onSelect: () => { stock += 1; w.std.gate.kept = true; w.pressed(); } });
        const drawn = () => b.render(b.props, {});
        drawn();
        b.onSelect();
        w.pass(5000);
        assert.equal(drawn().disabled, true, name);
        b.onSelect();
        assert.equal(stock, 1, name + ": locked while the start is kept");
        w.std.gate.kept = false;
        w.pass(1100);
        assert.ok(!drawn().disabled, name);
        b.onSelect();
        assert.equal(stock, 2, name + ": the press reaches the game");
        assert.equal(drawn().disabled, true, name);
        w.stop();
        assert.equal(w.timers.length, 0, name);
    }
});

test("a start that is called off or never comes gives the button back", async () => {
    const at = { ...AT, stage: 1 };
    const pick = (live) => model.pickState(state("a", { members: [JO, ARI], ...live }));
    const clear = pick(gate([]));
    const begun = model.startSeen(null, clear, { ...at, kept: true }, 1000);
    assert.equal(model.starting(begun, 2000), true);
    assert.equal(model.starting(model.startSeen(begun, pick(gate(["a"])), { ...at, kept: true }, 2000), 2000), false, "somebody isn't ready any more");
    assert.equal(model.startSeen(begun, pick({ host_left: true }), at, 2000), null);
    assert.equal(model.starting(model.startSeen(begun, pick({ race: RACE }), { ...at, stage: 2 }, 2000), 2000), false, "the next stage");
    assert.equal(model.starting(model.startSeen(null, clear, at, 1000), 1000), false, "nothing was pressed here");
    const first = model.startSeen(null, pick({ race: RACE }), { ...at, kept: true }, 1000);
    const lost = model.startSeen(first, pick({ race: RACE }), at, 30000);
    assert.equal(model.starting(model.startSeen(lost, clear, at, 30400), 30400), true, "the game took the press before the room said so");

    const w = run(state("a", { members: [JO, ARI], ...gate([]) }), { stage: 1, kept: true });
    await w.settle();
    const b = new w.Button({ label: "Start", subLabel: "Bahrain", onSelect() { } });
    w.std.gate.kept = false;
    w.set(state("a", { members: [JO, ARI], race: NEW_OPEN }));
    assert.equal(b.render(b.props, {}).disabled, true);
    w.pass(61000);
    assert.ok(!b.render(b.props, {}).disabled, "after a minute, without a word of the room");
    w.stop();
});

test("the last page of the results says which session is next, and only in company", () => {
    assert.deepEqual(word("a", {}, { screen: "PostPracticeSummary", stage: 4 }), { subLabel: "Next is Qualifying 1" });
    assert.deepEqual(word("h", {}, { screen: "PostQualifyingSummary", stage: 7 }), { subLabel: "Next is the race" });
    assert.equal(word("h", { members: [JO] }, { screen: "PostQualifyingSummary", stage: 7 }), null);
    assert.equal(word("a", {}, { screen: "PostRaceSummary", stage: 10 }), null);
});

const OUT = (stage, left, extra) => ({ screen: "PostQualifyingSummary", stage, out: { left, field: [1, 2, 3, 4] }, ...extra });
const line = (me, live, ctx) => (word(me, live, ctx) || {}).subLabel;

test("after a part of qualifying the button says whose game simulates the rest", () => {
    for (const stage of [5, 6, 14, 15]) {
        for (const me of ["h", "a", "b"])
            assert.equal(line(me, {}, OUT(stage, [2, 4])), `[F1M_SIMULATES_ALL_${stage}]`, "the host's cars are out, Ari is in");
        assert.equal(line("a", {}, OUT(stage, [1, 3])), `[F1M_SIMULATES_OWN_${stage}]`, "only Ari's are out");
        for (const me of ["h", "b"])
            assert.doesNotMatch(String(line(me, {}, OUT(stage, [1, 3]))), /SIMULATES/, "the host's own game goes on");
    }
    assert.match(line("a", {}, OUT(5, [1, 2, 3])), /^Next is /, "everybody goes on");
    for (const me of ["h", "a", "b"])
        assert.equal(line(me, {}, OUT(5, [4])), "[F1M_SIMULATES_ALL_5]", "no player is left: the game simulates it all the same");
    assert.equal(line("h", { members: [JO, { ...ARI, connected: false }, BO] }, OUT(5, [2])), "[F1M_SIMULATES_ALL_5]", "the one still in has left");
    assert.equal(line("h", { members: [JO, { ...ARI, spectator: true }, BO] }, OUT(5, [2])), "[F1M_SIMULATES_ALL_5]", "or only watches");
    for (const host of [{ ...JO, spectator: true }, { ...JO, team: 9 }])
        assert.match(line("a", { members: [host, ARI, BO] }, OUT(5, [4])), /^Next is /, "a host without a car of its own there");
    assert.equal(line("h", { members: [JO, { ...ARI, connected: false }] }, OUT(5, [2])), undefined, "alone, the game's own words stay");
    assert.match(line("a", { not_live: "an older launcher" }, OUT(5, [1])), /^Next is /);
    assert.match(line("h", {}, OUT(5, [2], { out: null })), /^Next is /, "the table isn't there");
    assert.match(line("h", {}, OUT(7, [2])), /^Next is /);
});

test("the simulated rest stands under the shared Continue, until its player has pressed", () => {
    const { lane } = world();
    const m = lane.model;
    const page = { screen: "PostQualifyingSummary", stage: 5, kept: false };
    const race = { ...RACE, together: { results: true, stage: 5, screen: page.screen, asked: ["h", "a"], ready: ["a"], may_go: false } };
    const said = () => plain(m.button(m.pickState(state("h", { members: [JO, ARI], race })), { ...AT, ...OUT(5, [2]) }));
    lane.leaving(page);
    assert.deepEqual(said(), { label: "Continue, 1 of 2", subLabel: "[F1M_SIMULATES_ALL_5]" });
    lane.leaving({ ...page, kept: true });
    assert.doesNotMatch(said().subLabel, /SIMULATES/);
});

test("who is still in comes from the game's own table, and only once that part has put cars out", () => {
    const std = (gone, stage = 5) => {
        const at = ["RaceSim", "PostRace", stage > 7 ? "SprintQualifyingStandings" : "QualifyingStandings", "Standings"].join("/");
        const cars = gone.map((eliminationStatus, i) => ({ driverID: i + 10, position: i, eliminationStatus }));
        return {
            race: { driver: (id) => ({ teamId: Math.floor((id - 10) / 2) + 1 }) },
            game: { data: { children: (path) => (path.join("/") === at ? cars.map((_, i) => i) : []), getMany: (path) => cars[path.at(-1)] } },
        };
    };
    const see = (gone, stage = 5, screen = "PostQualifyingSummary") => plain(model.knockout(std(gone, stage), screen, stage));
    assert.deepEqual(see([1, 1, 0, 1, 0, 0]), { left: [2, 3, 3], field: [1, 1, 2, 2, 3, 3] });
    assert.deepEqual(see([1, 2, 0, 0], 15), { left: [2, 2], field: [1, 1, 2, 2] });
    assert.equal(see([1, 1, 0, 0], 6), null, "Q2 has put nobody out yet");
    assert.equal(see([0, 0, 0, 0]), null);
    assert.equal(see([]), null);
    assert.equal(see([1, 1, 2, 0], 7), null, "nothing comes after Q3");
    assert.equal(see([1, 1, 0, 0], 5, "PostPracticeSummary"), null);
    const strange = std([1, 0]);
    strange.race.driver = () => null;
    assert.equal(model.knockout(strange, "PostQualifyingSummary", 5), null);
});

test("the line comes with the table, and the page stops looking for it when it closes", async () => {
    const w = run(state("a", {}), { screen: "PostQualifyingSummary", stage: 5 });
    await w.settle();
    let cars = [];
    let translate = (key) => "!" + key.slice(1, -1) + "!";
    w.std.game.peek = () => ({ translate: (key) => translate(key) });
    w.std.race = { driver: (id) => ({ teamId: Math.floor((id - 10) / 2) + 1 }) };
    Object.assign(w.std.game.data, { children: () => cars.map((_, i) => i), getMany: (at) => cars[at.at(-1)] });
    w.go("PostQualifyingSummary");
    const said = () => new w.Button({ label: "Continue", subLabel: "Q3 results", onSelect() { } }).render({ label: "Continue", subLabel: "Q3 results" }, {}).subLabel;
    assert.doesNotMatch(said(), /SIMULATES/);
    cars = [1, 1, 0, 0].map((eliminationStatus, i) => ({ driverID: i + 10, position: i, eliminationStatus }));
    w.pass(300);
    assert.doesNotMatch(said(), /SIMULATES/, "a game that has no words for it never shows the key");
    translate = () => "Q2 and Q3 will be simulated";
    w.set(state("a", { paused: { by: "h" } }));
    assert.match(said(), /\[F1M_SIMULATES_ALL_5\]/);
    w.stop();
    assert.equal(w.timers.length, 0);

    const never = run(state("a", {}), { screen: "PostQualifyingSummary", stage: 5 });
    await never.settle();
    never.std.race = w.std.race;
    Object.assign(never.std.game.data, { children: () => [], getMany: () => ({}) });
    never.go("PostQualifyingSummary");
    never.pass(60000);
    let pressed = 0;
    const b = new never.Button({ label: "Continue", onSelect() { pressed += 1; } });
    b.render(b.props, {});
    b.onSelect();
    assert.equal(pressed, 1, "without a table Continue is the game's as ever");
    assert.equal(never.timers.length, 0, "it gives up");
    never.stop();
});

test("each of those lines is there in every language of the game, and fits the button", () => {
    const { records } = JSON.parse(fs.readFileSync(path.join(here, "../registry/multiplayer.json"), "utf8"));
    const schema = JSON.parse(fs.readFileSync(path.join(here, "../../../std/schemas/string.json"), "utf8"));
    const kit = fs.readFileSync(path.join(dir, "kit.js"), "utf8");
    const gameText = vm.runInNewContext("(read) => " + kit.match(/function gameText\(label\) \{[^]*?\n    \}/)[0])(() => {});
    const languages = Object.keys(schema.properties).filter((l) => l !== "when" && l !== "es-MX").sort();
    for (const whose of ["ALL", "OWN"])
        for (const stage of [5, 6, 14, 15]) {
            const key = `F1M_SIMULATES_${whose}_${stage}`;
            const { data } = records.find((r) => r.registry === "string" && r.key === key);
            assert.ok(data.en, key);
            assert.equal(gameText(`[${key}]`), `[${key}]`, "the game looks the key up itself");
            assert.deepEqual(Object.keys(data).sort(), languages, key);
            for (const [language, text] of Object.entries(data)) {
                assert.ok(Words.width(text) <= Words.ROW, `${key} ${language}: ${Words.width(text)}`);
                assert.equal(text.includes(stage > 7 ? "SQ3" : "Q3"), true);
                assert.equal(text.includes(stage > 7 ? "SQ2" : "Q2"), stage === 5 || stage === 14);
            }
        }
});

test("a start that doesn't count is said on the start button, until it is pressed again", () => {
    const at = (more) => ({ ...AT, reads: () => true, ...more });
    const lost = { race: { ...RACE, start_lost: true } };
    const open = gate(["a"], { ready: false });
    open.race.start_lost = true;
    for (const l of [lost, open]) {
        const said = plain(model.button(state("a", l), at()));
        assert.match(said.label, /^I'm ready/);
        assert.equal(said.subLabel, "[F1M_PRESS_AGAIN]");
        assert.notEqual(plain(model.button(state("a", l), at({ kept: true }))).subLabel, "[F1M_PRESS_AGAIN]");
        assert.notEqual(plain(model.button(state("a", l), at({ reads: () => false }))).subLabel, "[F1M_PRESS_AGAIN]", "a game without the text");
    }
    assert.notEqual(plain(model.button(state("a", {}), at())).subLabel, "[F1M_PRESS_AGAIN]");
    const { records } = JSON.parse(fs.readFileSync(path.join(here, "../registry/multiplayer.json"), "utf8"));
    const schema = JSON.parse(fs.readFileSync(path.join(here, "../../../std/schemas/string.json"), "utf8"));
    const { data } = records.find((r) => r.registry === "string" && r.key === "F1M_PRESS_AGAIN");
    assert.deepEqual(Object.keys(data).sort(), Object.keys(schema.properties).filter((l) => l !== "when" && l !== "es-MX").sort());
    for (const [language, text] of Object.entries(data))
        assert.ok(Words.width(text) <= Words.ROW, `${language}: ${Words.width(text)}`);
});

const CHOICE = (by, more) => ({ members: [JO, ARI], race: { ...NEW, session_ready: false, chooses: true, choice: { id: 3, stage: 5, to: null, by, asked: ["h", "a"], decided: null, go: false, ...more } } });

test("the host wants to simulate: the guest agrees with the same button and can take it back", () => {
    const at = { stage: 5 };
    assert.deepEqual(word("a", CHOICE({ h: "simulate" }), at), { label: "Simulate too, 1 of 2", subLabel: "Jo wants to simulate Qualifying 1", vote: "simulate" });
    assert.deepEqual(word("a", CHOICE({ h: "simulate" }, { to: 9 }), at).subLabel, "Jo wants to simulate up to the race");
    assert.deepEqual(word("a", CHOICE({ h: "simulate", a: "simulate" }), at), { label: "Simulate, 2 of 2", subLabel: "Everyone agrees", vote: null });
    assert.deepEqual(word("a", CHOICE({ h: "simulate" }, { decided: "simulate" }), at), { label: "Simulating", subLabel: "Jo simulates Qualifying 1", disabled: true });
    assert.equal(word("a", CHOICE({ h: "simulate" }, { asked: ["h"] }), at).disabled, true, "a vote that doesn't count isn't asked for");
    assert.equal(word("a", CHOICE({ h: "simulate" }), { stage: 6 }).label, "I'm ready, 0 of 2", "a vote on another session");
});

test("a locked button swallows the press and looks locked, a vote is sent, and the parts button keeps the game's press", async () => {
    const w = run(state("a", { ...HOST({ step: "options" }), race: NEW }));
    const choices = [];
    await w.settle();
    let stock = 0;
    const b = new w.Button({ label: "Start", subLabel: "Bahrain", onSelect: () => { stock += 1; } });
    const drawn = () => b.render(b.props, {});
    assert.equal(drawn().disabled, true);
    b.onSelect();
    assert.equal(stock, 0);
    const parts = new w.Button({ subLabel: "[PRE_SESSION_CAR_X_COMPONENTS:CarNumber={1}]", onSelect: () => { stock += 10; } });
    const p = parts.render(parts.props, {});
    assert.deepEqual([p.label, p.subLabel, p.disabled], ["[STRING_LITERAL:Value=|Fit the parts|]", "[PRE_SESSION_CAR_X_COMPONENTS:CarNumber={1}]", undefined]);
    parts.onSelect();
    assert.equal(stock, 10);
    w.act.choice = (a) => { choices.push(plain(a)); return Promise.resolve({ ok: true }); };
    w.set(state("a", CHOICE({ h: "simulate" }, { stage: 1, to: 9 })));
    drawn();
    b.onSelect();
    await w.settle();
    assert.deepEqual([choices, stock], [[{ choice: "simulate", to: 9, alone: false }], 10]);
    w.stop();
});

test("every text fits the game's button, also with the longest name a player can have", () => {
    const long = { name: "WWWWWWWWWWWWWWWW" };
    const host = (more) => ({ members: [{ ...JO, ...long, ...more }, { ...ARI, ...long }] });
    for (const step of ["targets", "overview", "setup", "options", "simulating", "session", "results", null])
        for (const race of [NEW, { ...NEW, session_ready: false }, { ...NEW, follow: { from: 1, to: 2, by: "h", step: "loading" } }])
            for (const me of ["h", "a"]) {
                const b = word(me, { ...host({ step }), race });
                assert.ok(!b.label || Words.width(b.label) <= Words.TITLE_ROW, b.label);
                assert.ok(!b.subLabel || Words.width(b.subLabel) <= Words.ROW, b.subLabel);
            }
});

test("a long name is cut in the button's second row, so what the player does stays readable", () => {
    const LONG = "Maximilian Habsburg-Lothringen";
    const sub = (me, live, ctx) => { const b = word(me, live, ctx); return b && b.subLabel; };
    const room = (name) => ({ members: [{ ...JO, name }, { ...ARI, name }, { ...BO, name }] });
    assert.equal(sub("a", { ...room("Maximilian Habsburg"), ...gate(["a"]) }), "Maximilian Habsburg waits for you", "a name that fits stays whole");
    assert.equal(sub("a", { ...room(LONG), ...gate(["h"], { stopped: true }) }, { kept: true }), "Maximilian Habs\u2026 stopped the countdown");
    assert.equal(sub("h", { ...room(LONG), ...gate(["a"]) }, { kept: true, left: 30 }), "Waiting for Maximilian Habs\u2026, starts in 30 s");
    for (const name of ["W".repeat(32), LONG, "\u6f22".repeat(32)])
        for (const screen of ["PreSession", "SessionOverview"])
            for (const me of ["h", "a"])
                for (const live of [gate(["a"]), gate(["h"]), gate(["b"]), gate(["a", "b"]), gate(["a", "b"], { working: ["a", "b"] }), gate(["h"], { stopped: true }),
                    { host_left: true }, { race: { session: { session_type: 16 }, gate: null } }, { not_live: "x" }])
                    for (const kept of [false, true]) {
                        const said = sub(me, { ...room(name), ...live }, { screen, kept, left: 30, stage: 5 });
                        assert.ok(!said || Words.width(said) <= Words.ROW, said);
                    }
});
