import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { placeIn } from "./place-module.mjs";
import { tableModule } from "./table-module.mjs";
import { fileURLToPath } from "node:url";
import { layer, layered } from "./layer-module.mjs";
import { nativeModule } from "./native-module.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer");
const source = fs.readFileSync(path.join(root, "mp/finish.js"), "utf8");
const plain = (v) => JSON.parse(JSON.stringify(v));
const tick = () => new Promise((r) => setImmediate(r));

const h = (type, props, ...children) => ({ type, props: { ...(props || {}), children } });
const part = (name) => Object.assign((p) => h("div", { kit: name }, p.over, p.name, p.label, p.text, p.children), { kit: name });
const text = (node) => {
    if (node === null || node === undefined || typeof node === "boolean") return "";
    if (Array.isArray(node)) return node.map(text).filter(Boolean).join(" ");
    if (typeof node !== "object") return String(node);
    if (typeof node.type === "function") return node.type.prototype?.render ? text(new node.type(node.props).render(node.props)) : text(node.type(node.props));
    return text(node.props.children);
};
const find = (node, want) => {
    if (Array.isArray(node)) return node.map((n) => find(n, want)).find(Boolean) || null;
    if (!node || typeof node !== "object") return null;
    return want(node) ? node : find(node.props.children, want);
};

function setup(globals = {}) {
    const motion = [];
    const kit = {
        h, uses: 0, cls: (...a) => a.filter(Boolean).join(" "), teamVar: (t) => `var(--team${t})`,
        teamColour: (t) => ({ fill: `#00000${t}`, text: "#fff", ink: "#000" }),
        use() { kit.uses++; return () => { kit.uses--; }; },
    };
    for (const n of ["Title", "Text", "State", "PlayerName", "Button", "Icon"]) kit[n] = part(n);
    const Motion = {
        enter: (el, kind, o) => motion.push(["enter", kind, o]), stop: () => motion.push(["stop"]),
        count: (el, to) => motion.push(["count", to]), leave: () => Promise.resolve(true),
    };
    kit.model = { gameText: (t) => t };
    const Native = { append: (v, child) => h(v.type, v.props, v.props.children, child), find: () => null, create: (std) => {
        const undo = [];
        let gone = false;
        return {
            dialogOpen: () => nativeModule(layered(std.layers || [])).create({}).dialogOpen(),
            watchScreen: (fn) => { std.showScreen = (name) => fn({ name }); },
            wrap: (id, name, spec) => {
                std.game.require(id).then((m) => {
                    if (gone) return;
                    if (spec.state) { (std.rows = std.rows || {})[name] = spec; return; }
                    if (name !== "PostRaceTable" && name !== "TabBarWithInputIcons") return;
                    if (spec.props) { std.tabs = (props) => spec.when(props) ? spec.props(props) : props; return; }
                    const proto = m[name].prototype, stock = proto.render;
                    proto.render = function (props, state) {
                        const vnode = stock.call(this, props, state);
                        return spec.when(props) ? spec.render(vnode, { props, state, h }) : vnode;
                    };
                    undo.push(() => { proto.render = stock; });
                });
                return { redraw() { std.redraws = (std.redraws || 0) + 1; } };
            },
            remove: () => { gone = true; undo.forEach((f) => f()); },
        };
    } };
    let factory;
    vm.runInNewContext(source, { define: (_d, f) => { factory = f; }, Promise, setTimeout, clearTimeout, ...globals });
    return { mod: factory(kit, Motion, Native, placeIn(globals), tableModule(Native)), kit, motion };
}

const { model } = setup().mod;
const people = [
    { id: "h", name: "Alex", team: 1, host: true, connected: true },
    { id: "g", name: "Sam", team: 2, connected: true },
    { id: "k", name: "Kim", team: 3, connected: true },
];
const room = (me, extra = {}, members = people) => ({ room: { code: "X" }, live: { me, members, ...extra } });
const car = (driverId, teamId, order, more = {}) => ({ driverId, teamId, order, code: "D" + driverId, driver: "Driver" + driverId, start: null, lap: 80 + order, laps: 50, points: 0, out: null, part: 0, eliminated: null, ...more });

test("lap times round to the millisecond and carry into the minute", () => {
    assert.equal(model.lapText(81.234), "1:21.234");
    assert.equal(model.lapText(59.9996), "1:00.000");
    assert.equal(model.lapText(0), "No time");
    assert.equal(model.lapText(null), "No time");
});

test("places come from the order, whether the game counts from 0 or 1", () => {
    for (const base of [0, 1]) {
        const p = model.placed([car(7, 1, base + 1, { start: base }), car(8, 2, base, { start: base + 1 })]);
        assert.deepEqual(plain(p.map((c) => [c.driverId, c.place, c.change])), [[8, 1, 1], [7, 2, -1]]);
    }
    assert.equal(model.placed([car(1, 1, 0, { start: 5 })])[0].change, null, "a start list without its first place says nothing");
});

test("race: points decide, then the better finish, and a retired car has no change", () => {
    const r = model.result("race", [
        car(1, 1, 1, { points: 18, start: 3 }), car(2, 1, 4, { points: 0, out: "retired", start: 1 }),
        car(3, 2, 2, { points: 10, start: 2 }), car(4, 2, 3, { points: 8, start: 4 }), car(5, 9, 0, { points: 25, start: 0 }),
    ], room("g"));
    assert.deepEqual(plain(r.players.map((p) => [p.name, p.rank, p.points, p.best])), [["Alex", 1, 18, 2], ["Sam", 2, 18, 3]]);
    assert.equal(r.level, true);
    assert.equal(r.players[0].cars[1].change, null);
    assert.deepEqual(plain(r.absent), [{ id: "k", name: "Kim", why: "no car in this race" }]);
});

test("race: two players whose cars all retired share the rank", () => {
    const r = model.result("race", [car(1, 1, 0, { out: "retired" }), car(2, 2, 1, { out: "disqualified" })], room("h"));
    assert.deepEqual(plain(r.players.map((p) => p.rank)), [1, 1]);
    assert.equal(r.level, false);
});

test("practice and qualifying: the best placed lap leads, no time comes last and unranked, gaps stay within one part", () => {
    const r = model.result("qualifying", [
        car(1, 1, 0, { lap: null, part: 2 }), car(2, 2, 1, { lap: 80, part: 2 }), car(3, 2, 2, { lap: 79.5, part: 1, eliminated: 1 }), car(4, 3, 3, { lap: 80.25, part: 2 }),
    ], room("h"));
    assert.deepEqual(plain(r.players.map((p) => [p.name, p.rank])), [["Sam", 1], ["Kim", 2], ["Alex", null]]);
    assert.equal(r.players[0].cars[1].gap, null);
    assert.equal(r.players[1].cars[0].gap, 0.25);
});

test("a spectator is named and not ranked", () => {
    const r = model.result("race", [car(1, 1, 0)], room("h", {}, [people[0], { id: "s", name: "Lou", team: 1, spectator: true }]));
    assert.deepEqual(plain(r.absent), [{ id: "s", name: "Lou", why: "spectating" }]);
});

test("a guest's result is final only with the host's order for that very stage", () => {
    const g = room("g");
    assert.equal(model.verdict(room("h"), 9, null), "final");
    assert.equal(model.verdict(g, 9, null), "waiting");
    let o = model.follow(null, { state: "showing", quiet: true }, 9);
    assert.equal(model.verdict(g, 9, o), "paused");
    o = model.follow(o, { state: "finished" }, 9);
    assert.equal(model.verdict(g, 9, o), "waiting", "the last picture is not the order");
    assert.equal(model.verdict(g, 9, model.follow(o, { state: "failed" }, 9)), "missing");
    o = model.follow(o, { state: "ended" }, 9);
    assert.equal(model.verdict(g, 9, o), "waiting", "this game's own end is not the host's order");
    assert.equal(model.verdict(g, 9, { ...o, career: true }), "final");
    assert.equal(model.verdict(room("g", { final: { stage: 9, state: "final" } }), 9, o), "waiting", "final without an order");
    assert.equal(model.verdict(room("g", { final: { stage: 9, state: "final", order: [{ driver: 11 }] } }), 9, o), "final");
    assert.equal(model.verdict(room("g", { final: { stage: 9, state: "final", order: [{ driver: 11 }] } }), 7, o), "waiting");
    assert.equal(model.verdict(g, null, { final: null }), "waiting");
    assert.equal(model.verdict(room("g", { final: { stage: 9, state: "none" } }), 9, o), "missing", "the room's word goes first");
});

test("on the track: the host who pauses after the flag is told who waits, a guest why there is no order", () => {
    const s = { kind: "race", state: "chequered", paused: true };
    assert.match(model.trackLine(room("h"), s, 9, null), /Sam and Kim wait for the final order/);
    assert.equal(model.trackLine(room("h"), { ...s, paused: false }, 9, null), null);
    assert.match(model.trackLine(room("g"), s, 9, { quiet: true }), /host's game stands still/);
    assert.match(model.trackLine(room("g"), { ...s, state: "finished" }, 9, {}), /Waiting for the host's result/);
    assert.equal(model.trackLine(room("g"), { ...s, state: "active" }, 9, {}), null);
    assert.equal(model.trackLine(room("g"), s, 9, { career: true }), null);
});

test("crossing the line: once per car, players only, never for a retired car or a race already over", () => {
    const c = (carId, teamId, finished, more) => ({ carId, driverId: carId, teamId, finished, status: finished ? "finished" : "running", position: carId, startPosition: 4 - carId, driver: { lastName: "L" + carId }, ...more });
    const first = model.crossings(null, [c(1, 2, false), c(2, 9, false), c(3, 1, false)], room("g"), false);
    const second = model.crossings(first.seen, [c(1, 2, true), c(2, 9, true), c(3, 1, true, { status: "dnf" })], room("g"), true);
    assert.deepEqual(plain(second.fresh.map((x) => [x.name, x.me, x.place, x.change])), [["Sam", true, 1, 2]]);
    assert.equal(model.crossings(second.seen, [c(1, 2, true)], room("g"), true).fresh.length, 0);
    assert.equal(model.crossings(null, [c(1, 2, true)], room("g"), true).fresh.length, 0);
});

test("the queue keeps your own cars and drops the others past six", () => {
    const other = (k) => ({ key: k, me: false });
    const q = model.enqueue(["a", "b", "c", "d", "e", "f"].map(other), [other("g"), { key: "me", me: true }]);
    assert.deepEqual(plain(q.map((x) => x.key)), ["me", "a", "b", "c", "d", "e"]);
});

test("what comes next follows the game's own order, with a sprint weekend's as the fallback", () => {
    assert.equal(model.nextStage(4, [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10], false), 5);
    assert.equal(model.nextStage(1, null, true), 14);
    assert.equal(model.nextStage(12, null, true), 5);
    assert.equal(model.nextStage(9, null, false), null);
});

test("who is still looking is said only when the room says it", () => {
    assert.equal(model.lookingLine(room("h")), null);
    assert.equal(model.lookingLine(room("h", { looking: ["g", "h"] })), "Still looking: Sam.");
    assert.equal(model.lookingLine(room("h", { looking: [] })), "Nobody else is still looking.");
    assert.equal(model.lookingLine(room("h", { race: { gate: { waiting_for: ["g", "k"] } } })), "The next session waits for Sam and Kim.");
});

const GRID = [{ carId: 0, driverId: 11, teamId: 1 }, { carId: 1, driverId: 12, teamId: 2 }];
const RACE = {
    "RaceSim/PostRace/PostRaceStandings": { 0: { driverID: 11, racePosition: 1, startingPosition: 1, bestLapTime: 81, lapCount: 57 }, 1: { driverID: 12, racePosition: 2, startingPosition: 0, bestLapTime: 80.5, lapCount: 57 } },
    "RaceSim/PostRace/DriverStandings": { 0: { driverID: 11, pointGain: 25 }, 1: { driverID: 12, pointGain: 18, retiredFromRace: false } },
};

function fakeGame(state, opts = {}) {
    const classes = new Set();
    const windowListeners = [];
    const globals = {
        document: { getElementsByClassName: () => opts.panel || [], body: { classList: { add: (c) => classes.add(c), remove: (c) => classes.delete(c) } } },
        window: { addEventListener: (e, f) => windowListeners.push(f), removeEventListener: (e, f) => windowListeners.splice(windowListeners.indexOf(f), 1) },
    };
    const lane = setup(globals);
    class Component {
        constructor(props) { this.props = props; this.state = {}; this.base = {}; }
        setState(s) { Object.assign(this.state, s); this.redraws = (this.redraws || 0) + 1; }
    }
    class PostRaceTable { render(props) { return h("game-table", null, "GAME " + props.tableType); } }
    const original = PostRaceTable.prototype.render;
    const bus = {}, heard = {}, watchers = [], mounts = [], errors = [];
    const race = { session: { inSession: true, kind: "race", stage: 9, state: "active", weekendType: "normal" }, cars: GRID, carsFrom: { stage: 9 },
        driver: (id) => ({ teamId: id - 10, lastName: "L" + id, code: "C" + id }), carOfDriver: () => null };
    const std = {
        h, preact: { Component }, screen: { view: opts.view || "RaceWeekend" }, race, log: { error: (e) => errors.push(e) },
        game: {
            peek: () => null,
            require: (id) => Promise.resolve(opts.missing && id.endsWith(opts.missing) ? {} : { PostRaceTable, SortButtonDecorative: (p) => h("div", null, p.label), Tab: (p) => h("div", null, p.label),
                TeamLabel: (p) => h("div", null, "team" + p.teamID), TeamColorIndicator: () => null, SimpleButton: (p) => h("div", null, p.label), PostRaceResultItem: () => null,
                RacePositionLabel: (p) => h("div", null, p.retired ? "out" : "P" + p.currentPosition + "/" + (p.positionChange ?? "-")) }),
            data: {
                get: () => null, children: (p) => Object.keys(RACE[p.join("/")] || {}),
                getMany: (p) => { if (opts.broken) throw new Error("no data"); return RACE[p.slice(0, -1).join("/")][p.at(-1)]; },
            },
        },
        events: { on: (e, f) => { bus[e] = f; return { remove: () => { delete bus[e]; } }; } },
        native: { on: (e, f) => { heard[e] = f; return { remove: () => { delete heard[e]; } }; }, call: () => Promise.resolve(opts.feed ? { status: "ok", result: opts.feed } : { status: "refused" }) },
        ui: { mount: (area, C, props) => { const m = { area, C, props, update: (p) => { m.props = p; }, remove: () => { mounts.splice(mounts.indexOf(m), 1); } }; mounts.push(m); return m; } },
    };
    const store = { get: () => state, watch: (s, f) => { watchers.push(f); return () => watchers.splice(watchers.indexOf(f), 1); } };
    const stop = lane.mod.mount(std, store, {});
    const draw = (type, modifiers) => {
        const node = new PostRaceTable().render.call({ props: { tableType: type, modifiers }, state: {} }, { tableType: type, modifiers, tableItems: [] }, {});
        if (typeof node.type !== "function") return { out: node };
        const board = new node.type(node.props);
        board.componentWillMount();
        const again = () => board.render(board.props);
        const out = again();
        const refs = (n) => Array.isArray(n) ? n.forEach(refs) : n && typeof n === "object" && (n.props.ref && n.props.ref({}), refs(n.props.children));
        refs(out);
        board.componentDidMount();
        return { out, board, again };
    };
    return { ...lane, std, race, bus, heard, watchers, mounts, errors, classes, windowListeners, stop, draw, proto: PostRaceTable.prototype, original };
}

const tabBar = (over = {}) => ({ rootClassName: "PostRaceSummaryView_tabBar", tabs: ["results", "drivers", "constructors"], toggledIndex: 0, onChange() {}, ...over });

test("the race's tabs get one more, which shows the room's result; the game's own table and tabs stay", async () => {
    const g = fakeGame(room("h"));
    await tick();
    const went = [];
    const bar = g.std.tabs(tabBar({ onChange: (i) => went.push(i) }));
    assert.equal(bar.tabs.length, 4);
    assert.equal(bar.toggledIndex, 0);
    assert.equal(text(g.draw(0).out), "GAME 0", "nothing is added to the game's own table");
    bar.onChange(3);
    assert.deepEqual(went, [0]);
    assert.equal(g.std.tabs(tabBar()).toggledIndex, 3);
    const seen = text(g.draw(0).out);
    assert.match(seen, /Room result \[POS_SYMBOL\] Player/);
    assert.ok(seen.indexOf("Alex") < seen.indexOf("Sam"), "best of the room first");
    assert.match(seen, /1 Alex team1 C11 P1\/1 - 1:21\.000 25/);
    assert.match(seen, /Kim No car in this race/);
    assert.match(seen, /Next: back to the team\./);
    assert.doesNotMatch(seen, /GAME|All cars/);
    assert.equal(text(g.draw(1).out), "GAME 1");
    assert.equal(g.std.tabs(tabBar({ toggledIndex: 1 })).toggledIndex, 1);
    g.std.tabs(tabBar({ onChange: (i) => went.push(i) })).onChange(0);
    assert.deepEqual(went, [0, 0]);
    assert.equal(text(g.draw(0).out), "GAME 0");
    assert.equal(g.std.tabs({ rootClassName: "other", tabs: [] }).tabs.length, 0, "other tab bars are left alone");
    assert.deepEqual(g.errors, []);
});

test("a guest's championship is the host's where the two differ, and needs no word then", async () => {
    const drivers = (points) => ({ 0: { driverID: 11, currentPosition: 1, currentPoints: points[0], pointGain: 25, positionChange: 0 }, 1: { driverID: 12, currentPosition: 2, currentPoints: points[1], pointGain: 18, positionChange: 0 } });
    const saved = RACE["RaceSim/PostRace/DriverStandings"];
    RACE["RaceSim/PostRace/DriverStandings"] = drivers([60, 58]);
    try {
        const told = (rows) => room("g", { final: { stage: 9, state: "waiting" }, race: { together: { tables: { drivers: rows, teams: [] } } } });
        const row = (id) => ({ props: { context: ["RaceSim", "PostRace", "DriverStandings", String(id)] } });
        const play = async (state) => {
            const g = fakeGame(state);
            g.std.game.data.get = (at, name) => (name === "driverID" ? RACE["RaceSim/PostRace/DriverStandings"][at.at(-1)].driverID : name === "driverFullName" ? "Driver " + at.at(-1) : null);
            await tick();
            return g;
        };
        const g = await play(told([[12, 61, 25, 1], [11, 60, 18, -1]]));
        const spec = g.std.rows.PostRaceDriverItem;
        assert.equal(spec.when({}, row(0)), true);
        assert.deepEqual({ ...spec.state({ currentPosition: 1, currentPoints: 60 }, row(0)) }, { currentPosition: 1, currentPoints: 61, pointGain: 25, positionChange: 1, driverFullName: "Driver 12", teamID: 2 });
        assert.equal(spec.props({ modifiers: "" }, row(0)).modifiers, "highlightedRow", "Sam's own driver leads there");
        assert.equal(spec.props({ modifiers: "highlightedRow" }, row(1)).modifiers, "");
        assert.equal(text(g.draw(1).out), "GAME 1", "no warning over the host's own numbers");
        assert.match(text(g.draw(2).out), /Not final yet/, "the teams' table isn't known");

        const equal = await play(told([[11, 60, 25, 0], [12, 58, 18, 0]]));
        assert.equal(equal.std.rows.PostRaceDriverItem.when({}, row(0)), false);
        assert.equal(text(equal.draw(1).out), "GAME 1");
        const other = await play(told([[11, 60, 25, 0], [19, 58, 18, 0]]));
        assert.equal(other.std.rows.PostRaceDriverItem.when({}, row(0)), false, "another field is never mixed in");
        assert.match(text(other.draw(1).out), /Not final yet/);
        const none = await play(room("g", { final: { stage: 9, state: "waiting" } }));
        assert.equal(none.std.rows.PostRaceDriverItem.when({}, row(0)), false);
        assert.match(text(none.draw(1).out), /Not final yet/);
    } finally {
        RACE["RaceSim/PostRace/DriverStandings"] = saved;
    }
});

test("a results screen without tabs has a button in its title row", async () => {
    const g = fakeGame(room("h"));
    await tick();
    const { out, board, again } = g.draw(0);
    assert.match(text(out), /^GAME 0 Room result$/);
    find(out, (n) => n.props.label === "Room result").props.onSelect();
    assert.equal(board.redraws, 1);
    assert.match(text(again()), /Alex.*All cars/);
    assert.doesNotMatch(text(again()), /GAME/);
});

test("without one of the game's table parts everything stays the game's", async () => {
    const g = fakeGame(room("h"), { missing: "TeamLabel" });
    await tick();
    assert.equal(text(g.draw(0).out), "GAME 0");
    assert.equal(g.std.tabs(tabBar()).tabs.length, 3);
    assert.equal(g.errors.length, 1);
});

test("points run up once, are still when the table is opened again, and run again for the next session", async () => {
    const g = fakeGame(room("h"));
    await tick();
    const counts = () => {
        g.motion.length = 0;
        g.draw(0);
        return g.motion.filter((m) => m[0] === "count").map((m) => m[1]);
    };
    g.bus.poll();
    assert.deepEqual(counts(), [], "not while the game's own table is shown");
    const show = () => g.std.tabs(tabBar()).onChange(3);
    show();
    assert.deepEqual(counts(), [25, 18]);
    assert.deepEqual(counts(), []);
    g.race.session.inSession = false;
    g.bus.poll();
    assert.deepEqual(counts(), [], "the screens after the session are not a new one");
    g.race.session.inSession = true;
    g.bus.poll();
    show();
    assert.deepEqual(counts(), [25, 18]);
});

const importing = { not_live: "this game is taking the host's career", not_live_kind: "importing" };
const takeCareer = (g, state, after = {}) => {
    Object.assign(state.live, importing);
    g.watchers.forEach((f) => f());
    Object.assign(state.live, { not_live: null, not_live_kind: null, ...after });
    g.watchers.forEach((f) => f());
};

test("last weekend's career is not this weekend's result", async () => {
    const state = room("g");
    const g = fakeGame(state);
    await tick();
    g.std.tabs(tabBar());
    g.bus.poll();
    g.race.session.inSession = false;
    g.bus.poll();
    takeCareer(g, state);
    assert.equal(text(g.draw(0).out), "GAME 0");
    g.race.session.inSession = true;
    g.bus.poll();
    assert.match(text(g.draw(0).out), /^GAME 0 Not final yet\./);
    takeCareer(g, state);
    assert.match(text(g.draw(0).out), /^GAME 0 Not final yet\./, "a career taken before the session is over is not its result");
});

test("without the host's order the mark goes once the host's career is taken, and the Room tab has only this game's places", async () => {
    const state = room("g");
    const g = fakeGame(state);
    await tick();
    g.race.session.inSession = false;
    g.heard["race.puppet_feed"]({ state: "ended" });
    const bar = g.std.tabs(tabBar());
    assert.equal(bar.tabs.length, 4);
    assert.equal(bar.tabs[3].props.notificationIcon, false);
    for (const type of [0, 1]) assert.equal(text(g.draw(type).out), `GAME ${type} Not final yet. Waiting for the host's result.`);
    bar.onChange(3);
    const places = () => {
        const seen = text(g.draw(0).out);
        assert.match(seen, /^Order in your game /);
        assert.match(seen, /1 Alex team1 C11 P1\/- - 2 Sam team2 C12 P2\/- -/);
        assert.doesNotMatch(seen, /Room result|POINTS|BEST|25|18|1:2|compared/);
        return seen;
    };
    assert.match(places(), /Not final yet\. Waiting for the host's result\./);
    takeCareer(g, state, { blocked: "it failed" });
    assert.match(places(), /Not final yet/, "an import that failed proves nothing");
    state.live.blocked = null;
    takeCareer(g, state);
    assert.doesNotMatch(places(), /Not final/);
    g.std.tabs(tabBar()).onChange(0);
    for (const type of [0, 1]) assert.equal(text(g.draw(type).out), `GAME ${type}`);
    g.stop();
    assert.equal(g.std.tabs(tabBar()).tabs.length, 3);
});

const hostSays = (order) => ({ final: { stage: 9, state: "final", order: order && order.map(({ driver, ...r }) => ({ car: driver - 11, team: driver - 10, ...r })) } });

test("the host's cars become drivers only when every one fits this game's", () => {
    const order = (rows, cars = GRID) => plain(model.withDrivers(room("g", { final: { stage: 9, state: "final", order: rows } }), cars).live.final.order);
    const a = { car: 1, team: 2, lap: 80 }, b = { car: 0, team: 1, lap: null };
    assert.deepEqual(order([a, b]).map((r) => r.driver), [12, 11]);
    assert.equal(order([a, { ...b, team: 3 }]), null, "another team");
    assert.equal(order([a, { ...b, car: 7 }]), null, "a car this game doesn't have");
    assert.equal(order([a, a]), null, "one car twice");
    assert.equal(order([a, b], []), null);
    const none = room("g");
    assert.equal(model.withDrivers(none, GRID), none);
});

test("cars of another session never name the drivers", async () => {
    const g = fakeGame(room("g", hostSays([{ driver: 12 }, { driver: 11 }])));
    await tick();
    g.std.tabs(tabBar());
    g.race.carsFrom = { stage: 7 };
    assert.match(text(g.draw(0).out), /^GAME 0 Not final yet/);
    g.race.carsFrom = { stage: 9 };
    assert.match(text(g.draw(0).out), /It differs/);
});

test("the room may say itself that the host's career is taken", () => {
    const state = room("g", { final: { stage: 9, state: "none", career: true } });
    assert.equal(model.verdict(state, 9, {}), "final");
    assert.equal(model.verdict(state, 7, {}), "waiting");
});

test("condition 1: the game's own tab says not final until the host's result is there", async () => {
    const state = room("g");
    const g = fakeGame(state);
    await tick();
    for (const type of [0, 1, 2]) assert.match(text(g.draw(type).out), new RegExp(`^GAME ${type} Not final yet\\.`));
    state.live.final = { stage: 9, state: "waiting" };
    assert.match(text(g.draw(0).out), /^GAME 0 Not final yet\./);
});

test("condition 2: a matching result takes the mark away, another one is told, highlighted and shown as the host's", async () => {
    const own = [{ driver: 11, points: 25 }, { driver: 12, points: 18 }];
    const swapped = [{ driver: 12, points: 25, lap: 80.5 }, { driver: 11, points: 18, lap: 81 }];
    const differs = /The host's result counts\. It differs from what your game shows\./;
    const blip = (g) => g.std.tabs(tabBar()).tabs[3].props.notificationIcon;
    const start = async (order) => { const g = fakeGame(room("g", hostSays(order))); await tick(); g.std.tabs(tabBar()); return g; };

    let g = await start(own);
    assert.equal(text(g.draw(0).out), "GAME 0");
    assert.equal(text(g.draw(1).out), "GAME 1");
    assert.equal(blip(g), false);

    g = await start(swapped);
    for (const type of [0, 1, 2]) assert.match(text(g.draw(type).out), differs);
    assert.match(text(g.draw(0).out), /^GAME 0/, "the game's own table stays");
    assert.equal(blip(g), true);
    g.std.tabs(tabBar()).onChange(3);
    assert.equal(blip(g), false);
    const seen = text(g.draw(0).out);
    assert.match(seen, differs);
    assert.match(seen, /1 Sam team2 C12 P1.* 25 .*2 Alex team1 C11 P2.* 18/);
    g = await start(swapped.map(({ driver, lap }) => ({ driver, lap })));
    g.std.tabs(tabBar()).onChange(3);
    assert.doesNotMatch(text(g.draw(0).out), / 25| 18/, "no points of this game beside the host's order");
    assert.deepEqual(g.errors, []);

    g = await start([own[0], { driver: 12, points: 18, out: "retired" }]);
    assert.match(text(g.draw(0).out), differs, "same places, another retirement");
    g = await start([{ driver: 11, points: 26 }, own[1]]);
    assert.match(text(g.draw(0).out), differs, "same places, other points");
    g = await start(undefined);
    assert.match(text(g.draw(0).out), /^GAME 0 Not final yet\./, "final without an order is not a match");
    g = fakeGame(room("g", hostSays(own)), { broken: true });
    await tick();
    assert.match(text(g.draw(0).out), /^GAME 0 The host's result counts\. It couldn't be compared/, "a table that can't be read is not a match");
});

test("the game's films after the race carry the mark too, and tell a result that differs", async () => {
    const state = room("g");
    const g = fakeGame(state);
    await tick();
    g.std.showScreen("RaceOutroCinematics");
    g.bus.poll();
    assert.equal(g.mounts[0].props.line, "Not final yet. Waiting for the host's result.");
    Object.assign(state.live, hostSays([{ driver: 12 }, { driver: 11 }]));
    g.bus.poll();
    assert.match(g.mounts[0].props.line, /It differs from what your game shows/);
    g.std.showScreen("PostRaceSummary");
    state.live.final.order.reverse();
    g.bus.poll();
    assert.equal(g.mounts.filter((m) => !m.removed).length, 0);
});

test("condition 3: a host who is gone, or a result that never comes, is told with what happens to the career", async () => {
    const link = "is gone. The career is safe up to the last finished day, and the room goes on by itself when they are back.";
    const state = room("g", { host_left: true });
    const g = fakeGame(state);
    await tick();
    g.std.tabs(tabBar());
    for (const type of [0, 1]) assert.equal(text(g.draw(type).out), `GAME ${type} Not final. Alex ${link}`);
    assert.equal(model.trackLine(state, { kind: "race", state: "finished" }, 9, {}), "Not final. Alex is gone.");
    state.live.members = people.slice(1);
    assert.equal(text(g.draw(0).out), `GAME 0 Not final. The host ${link}`);
    state.live.final = { stage: 9, state: "none" };
    assert.match(text(g.draw(0).out), /is gone/);
    state.live.host_left = false;
    assert.match(text(g.draw(0).out), /didn't arrive\. It counts and comes with the next career update\./);
    state.live.host_left = true;
    Object.assign(state.live, hostSays([{ driver: 11 }, { driver: 12 }]));
    assert.equal(text(g.draw(0).out), "GAME 0", "a host who left after sending the result changes nothing");
});

test("a view that opens after the host's result failed asks the core once and says so", async () => {
    const g = fakeGame(room("g"), { feed: { state: "failed" } });
    await tick();
    assert.match(text(g.draw(0).out), /didn't arrive/);
});

test("no room, the overview's table and broken data all give the game's own table", async () => {
    let g = fakeGame({ room: null, live: null });
    await tick();
    assert.equal(text(g.draw(0).out), "GAME 0");
    g = fakeGame(room("h"));
    await tick();
    assert.equal(text(g.draw(7, "qualifyTitle").out), "GAME 7");
    g = fakeGame(room("h"), { broken: true });
    await tick();
    assert.equal(text(g.draw(0).out), "GAME 0");
    assert.equal(g.errors.length, 1);
});

test("crossing the line mounts one moment, a key skips it, and stop leaves nothing behind", async () => {
    const g = fakeGame(room("g"));
    await tick();
    const c = (finished) => ({ carId: 1, driverId: 12, teamId: 2, finished, status: finished ? "finished" : "running", position: 1, startPosition: 1, driver: { lastName: "Norris" } });
    g.race.cars = [c(false)];
    g.bus.poll();
    assert.equal(g.mounts.length, 0);
    g.race.session.state = "chequered";
    g.race.cars = [c(true)];
    g.bus.poll();
    assert.equal(g.mounts.length, 1);
    assert.equal(g.mounts[0].props.moment.name, "Sam");
    assert.equal(g.windowListeners.length, 2);
    g.windowListeners[0]();
    assert.equal(g.mounts[0].props.moment, null);
    assert.match(g.mounts[0].props.line, /Not final yet/);
    assert.equal(g.windowListeners.length, 0);
    g.stop();
    assert.equal(g.mounts.length, 0);
    assert.equal(g.proto.render, g.original);
    assert.deepEqual([Object.keys(g.bus), Object.keys(g.heard), g.watchers.length, g.kit.uses], [[], [], 0, 0]);
});

test("the line steps aside while the room's race control panel is open", async () => {
    const opts = { panel: [] };
    const g = fakeGame(room("g"), opts);
    await tick();
    g.race.session.state = "chequered";
    g.bus.poll();
    assert.match(g.mounts[0].props.line, /Not final yet/);
    opts.panel = [{}];
    g.bus.poll();
    assert.equal(g.mounts.length, 0);
    opts.panel = [];
    g.bus.poll();
    assert.equal(g.mounts.length, 1);
    g.stop();
});

test("a moment never covers a dialog of the game", async () => {
    const g = fakeGame(room("g"));
    await tick();
    const c = (finished) => ({ carId: 1, driverId: 12, teamId: 2, finished, status: "finished", position: 1, startPosition: 1, driver: null });
    g.race.cars = [c(false)];
    g.bus.poll();
    g.std.layers = [layer(10)];
    g.race.session.state = "chequered";
    g.race.cars = [c(true)];
    g.bus.poll();
    assert.equal(g.mounts[0].props.moment, null);
    assert.match(g.mounts[0].props.line, /Not final yet/);
    g.stop();
});

test("the tutorial's empty layer keeps no moment back, one that speaks does", async () => {
    for (const [shows, held] of [[[], false], [["TutorialComms_root"], true]]) {
        const g = fakeGame(room("g"));
        await tick();
        const c = (finished) => ({ carId: 1, driverId: 12, teamId: 2, finished, status: "finished", position: 1, startPosition: 1, driver: null });
        g.race.cars = [c(false)];
        g.bus.poll();
        g.std.layers = [layer(9, ...shows)];
        g.race.session.state = "chequered";
        g.race.cars = [c(true)];
        g.bus.poll();
        assert.equal(g.mounts[0].props.moment === null, held, "tutorial layer showing " + shows);
        g.stop();
    }
});

test("leaving before the game's table has loaded patches nothing, and other views are left alone", async () => {
    const g = fakeGame(room("h"));
    g.stop();
    await tick();
    assert.equal(g.proto.render, g.original);
    const menu = fakeGame(room("h"), { view: "Frontend" });
    await tick();
    assert.equal(menu.proto.render, menu.original);
    assert.deepEqual(Object.keys(menu.bus), []);
});

test("the stylesheet keeps to what the game's interface can draw", () => {
    const css = fs.readFileSync(path.join(root, "mp/finish.css"), "utf8");
    assert.doesNotMatch(css, /grid|border-radius|infinite|var\([^)]*,/);
});
