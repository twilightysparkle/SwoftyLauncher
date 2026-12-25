import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { clockIn } from "./clock-module.mjs";
import { fileURLToPath } from "node:url";
import { Note } from "./note-module.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const mp = path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer/mp");

// The parts of the store's model that hub.js reads, for a tree where mp/store.js isn't merged yet.
function storeModel() {
    const live = (s) => (s && s.room && s.live) || null;
    const members = (s) => (live(s) && live(s).members) || [];
    const me = (s) => members(s).find((m) => m.id === live(s).me) || null;
    const day = (s) => (live(s) && live(s).day) || null;
    const race = (s) => (live(s) && live(s).race) || null;
    const gate = (s) => (race(s) && race(s).gate) || null;
    const byIds = (s, ids) => members(s).filter((m) => (ids || []).includes(m.id));
    const isHost = (s) => !!(me(s) && me(s).host);
    return {
        live, members, me, day, race, gate, byIds, isHost,
        hasTeam: (m) => typeof m.team === "number" && m.team > 0,
        teamName: (s, id) => (typeof id === "number" && id > 0 ? (s.room.team_names || {})[id] || "Team " + id : null),
        playerName: (s, id) => (members(s).find((m) => m.id === id) || {}).name || "A player",
        waitingFor: (s) => byIds(s, gate(s) ? gate(s).waiting_for : day(s) && day(s).waiting_for),
        situation: (s) => {
            const l = live(s);
            if (!s || !s.asked) return "asking";
            if (!s.room) return "no_room";
            if (s.link && s.link.state === "closed") return "closed";
            if (s.link && s.link.state === "down") return "reconnecting";
            if (!l) return "no_career";
            if (l.host_left) return "host_left";
            if (l.not_live) return "not_live";
            if (l.paused) return "paused";
            if (gate(s)) return "session_start";
            if (race(s) && race(s).session) return "session";
            if (!day(s)) return "idle";
            if (day(s).advancing) return "advancing";
            return me(s) && me(s).ready ? "ready" : "working";
        },
    };
}

function amd(file, deps, globals) {
    let factory = null;
    vm.runInNewContext(fs.readFileSync(path.join(mp, file), "utf8"), Object.assign({ define: (_d, f) => { factory = f; }, Promise, Date, console }, globals));
    return factory(...deps);
}

class Component {
    constructor(props) { this.props = props; this.state = {}; }
    setState(s) { this.state = Object.assign({}, this.state, s); this.updates = (this.updates || 0) + 1; }
    forceUpdate() { this.updates = (this.updates || 0) + 1; }
}

const flat = (list) => list.flat(Infinity).filter((c) => c !== null && c !== undefined && c !== false);
const h = (nodeName, attributes, ...children) => ({ nodeName, attributes: attributes || {}, children: flat(children) });

function text(node) {
    if (node === null || node === undefined) return "";
    if (typeof node !== "object") return String(node);
    const a = node.attributes || {};
    const cells = (a.rows || []).map((r) => Object.values(r.cells).map((c) => (c && typeof c === "object" ? text(c) : String(c))).join("|"));
    return cells.concat([a.text, a.over, a.sub, a.stateText, a.label, a.name, a.note].filter((x) => typeof x === "string")).concat([a.title].filter(Boolean).map(text), node.children.map(text)).join("|");
}

const realKit = amd("kit.js", [Note]);
const realNames = realKit.names;
const lineups = { followed: [], stopped: 0 };
const teams = { model: Object.assign({}, amd("teams.js", []).model, { lineups: () => ({ follow: (t) => { lineups.followed = t; }, of: (t) => (t === 1 ? ["Berg", "Larsen"] : [undefined, null]), stop: () => { lineups.stopped++; } }) }) };
const chat = { on: false, opened: 0, open: () => { chat.opened++; }, Entry: () => (chat.on ? {} : null) };
const kit = () => {
    const calls = { used: 0, released: 0 };
    const named = (n) => Object.defineProperty(() => null, "name", { value: n });
    return { calls, h, use: () => { calls.used++; return () => { calls.released++; }; }, ready: () => Promise.resolve(true), cls: (...a) => a.filter(Boolean).join(" "), teamVar: (t) => "var(--team" + t + ")", teamColour: () => ({ fill: "#112233", text: "#FFFFFF" }), names: realNames, nameTail: realKit.nameTail, TeamMark: named("TeamMark"), Title: named("Title"), Text: named("Text"), Row: named("Row"), Panel: named("Panel"), Table: named("Table"), InfoPanel: named("InfoPanel"), SubTitle: named("SubTitle"), PlayerName: named("PlayerName"), model: { gameText: (t) => t }, Button: named("Button") };
};
const motion = () => {
    const seen = [];
    return { seen, enter: (el, kind) => { seen.push([el, kind]); }, swap: (el) => { seen.push([el, "swap"]); }, stop: (el) => { seen.push([el, "stop"]); } };
};

// What hub.js uses of mp/native.js: one wrap of a game component, applied to its prototype like the real one.
const native = (missing) => {
    const calls = { redraws: 0, removed: 0, tab: null };
    return {
        calls,
        addClass: (v, name) => Object.assign({}, v, { attributes: Object.assign({}, v.attributes, { className: v.attributes.className + " " + name }) }),
        append: (v, child) => Object.assign({}, v, { children: v.children.concat([child]) }),
        create: () => ({
            wrap: (id, name, spec) => {
                if (name === "NavTab") {
                    calls.tab = { id, spec };
                    return { ready: Promise.resolve(true), redraw: () => {} };
                }
                calls.wrapped = [id, name];
                calls.draw = (props, tree) => (spec.when(props) ? spec.render(tree) : tree);
                return { ready: Promise.resolve(!missing), redraw: () => { calls.redraws++; } };
            },
            remove: () => { calls.removed++; },
        }),
    };
};

const model = amd("hub.js", [kit(), motion(), { model: storeModel() }, native(), teams, chat, clockIn()]).model;
const same = (a, b, why) => assert.equal(JSON.stringify(a), JSON.stringify(b), why);

const ari = { id: "a", name: "Ari", team: 1, host: true, connected: true, ready: false };
const jo = { id: "b", name: "Jo", team: 3, connected: true, ready: false };
const kim = { id: "c", name: "Kim", team: 4, connected: true, ready: false };

function room(live, more) {
    return Object.assign({
        asked: true, room: { code: "TEST01", team_names: { 1: "Ferrari", 3: "Red Bull" } }, link: { state: "live" }, notices: [], busy: null,
        live: Object.assign({ phase: 2, me: "a", members: [ari, jo, kim], day: { date: "2026-02-23", waiting_for: ["a", "b", "c"], advancing: false } }, live),
    }, more);
}
const ready = (m) => Object.assign({}, m, { ready: true });

test("the room has one state in a few words", () => {
    const title = (s) => model.now(s).title;
    assert.equal(model.now({ asked: true, room: null }), null);
    assert.equal(title(room({})), "Waiting for you, Jo and Kim");
    assert.equal(model.line(room({})).title, "Waiting for you and 2 more");
    assert.equal(title(room({ members: [ari, ready(jo), kim] })), "Waiting for you and Kim");
    assert.equal(title(room({ members: [ari, ready(jo), ready(kim)] })), "Waiting for you");
    assert.equal(title(room({ members: [ari] })), "Only you are here");
    assert.equal(title(room({ members: [ready(ari), jo, ready(kim)], day: { waiting_for: ["b"] } })), "Waiting for Jo");
    assert.equal(title(room({ members: [ready(ari), jo, kim], day: { waiting_for: ["b", "c"] } })), "Waiting for Jo and Kim");
    assert.equal(title(room({ members: [ready(ari), ready(jo)], day: { waiting_for: [] } })), "Everyone is ready");
    assert.equal(title(room({ day: { advancing: true, next: "2026-03-03", waiting_for: [] } })), "Moving to 3 Mar");
    assert.equal(title(room({ host_left: true })), "Host away");
    assert.equal(title(room({ me: "b", not_live: "why" })), "Not live");
    assert.equal(title(room({ paused: { member: "b", name: "Jo", capability: "x" } })), "Paused");
    assert.equal(title(room({ race: { session: "Practice 1" } })), "Practice 1 is on");
    assert.equal(title(room({ race: { gate: { waiting_for: ["b"] } } })), "Waiting for Jo");
    assert.equal(title(room({}, { link: { state: "down" } })), "Reconnecting");
    [{ host_left: true }, { not_live: "why" }, { paused: { member: "b" } }].forEach((l) => assert.equal(model.now(room(l)).note, "", "the link screen explains it"));
    assert.equal(title(room({ me: "b", members: [ari, Object.assign({}, jo, { spectator: true })], day: { waiting_for: ["a"] } })), "Waiting for Ari");
});

test("a player's state is a word, and where they are only when the room says so", () => {
    const st = (m, live) => model.playerState(room(live || {}), m).text;
    assert.equal(st(jo), "Not ready");
    assert.equal(st(Object.assign({}, jo, { where: "inbox" })), "Inbox");
    assert.equal(st(Object.assign({}, jo, { where: "toString" })), "Not ready", "an unknown place is not shown");
    assert.equal(st(Object.assign(ready(jo), { where: "inbox" })), "Ready");
    assert.equal(st(Object.assign({}, jo, { connected: false })), "Away");
    assert.equal(st(Object.assign({}, jo, { live: { missing: ["x"] } })), "Can't play");
    assert.equal(st(jo, { race: { gate: { waiting_for: ["b"] } } }), "Setting up");
    assert.equal(st(ready(jo), { race: { session: "Practice 1" } }), "In the session");
    assert.equal(st(jo, { race: { gate: { waiting_for: ["b"], parts: [{ member: "b" }] } } }), "Needs parts");
    assert.equal(st(kim, { me: "b", race: { gate: { waiting_for: ["b"] } } }), "", "a guest is not told about the others");
});

test("the game's screens map to places", () => {
    same(["Dashboard", "Inbox", "CarWarehouse", "HQStaff", "StaffDetails", "StaffEngineeringCarsCurrentProjects", "SponsorTargetsPreRaceDriver", "ContractNegotiationCameFromScouting", "GameOver"].map(model.placeOf),
        ["home", "inbox", "factory", "facilities", "staff", "factory", "weekend", "scouting", null]);
});

test("a full room keeps the players it waits for in the line", () => {
    const many = Array.from({ length: 10 }, (_, i) => ({ id: "p" + i, name: "P" + i, team: i + 1, connected: true, ready: i !== 8, host: i === 0 }));
    const v = model.line(room({ me: "p0", members: many, day: { waiting_for: ["p8"] } }));
    same(v.players.map((p) => p.id), ["p0", "p8"]);
    assert.equal(v.more, 8);
});

test("only what changed moves", () => {
    const at = (members, wait) => model.line(room({ members, day: { waiting_for: wait } }));
    const a = at([ari, jo], ["a", "b"]);
    same(model.changes(a, at([ari, jo], ["a", "b"])), { joined: [], ready: [], left: [], back: [], title: false, all: false });
    const b = model.changes(a, at([ari, ready(jo)], ["a"]));
    same([b.ready, b.title], [["b"], true]);
    same(model.changes(a, at([ari, jo, kim], ["a", "b", "c"])).joined, ["c"]);
    same(model.changes(a, at([ari, Object.assign({}, jo, { connected: false })], ["a", "b"])).left, ["b"]);
    assert.equal(model.changes(at([ready(ari), jo], ["b"]), at([ready(ari), ready(jo)], [])).all, true);
});

test("events are newest first and show a time, or a date for another day", () => {
    const v = model.page(room({}, { notices: [{ id: 1, text: "old", at: 10 }, { id: 2, text: "new", at: 20 }, { id: 3, text: "", at: 30 }] }));
    same(v.events.map((e) => e.text), ["new", "old"]);
    const d = new Date(2026, 1, 3, 9, 5);
    assert.equal(model.clock(d.getTime() / 1000, new Date(2026, 1, 3, 20, 0)), "09:05");
    assert.equal(model.clock(d.getTime(), new Date(2026, 1, 4)), "3 Feb");
    assert.equal(model.clock(1798008598, new Date(1798008600000), 660), "17:49", "by the launcher's word");
});

function game() {
    const heard = [];
    const callbacks = [];
    let at = 1;
    const nav = {
        onChange: { add: (f) => callbacks.push(f), remove: (f) => callbacks.splice(callbacks.indexOf(f), 1), dispatch: (e) => { heard.push(e.screenID); callbacks.slice().forEach((f) => f(e)); } },
        get: () => at,
        set: (id) => { if (id === at) return; at = id; nav.onChange.dispatch({ screenID: id }); },
    };
    class TeamManagementHeader extends Component {
        render() { return h("div", null, h("div", null, h("i"), h("b"))); }
    }
    const data = { screens: [{ id: 1 }, { id: 3 }], screensLUT: { 1: {}, 3: {} } };
    return { heard, callbacks, nav, data, TeamManagementHeader };
}

function start(g, options) {
    const o = options || {};
    const Kit = kit();
    const Motion = motion();
    const Native = native(o.noStatusBar);
    const hub = amd("hub.js", [Kit, Motion, { model: storeModel() }, Native, teams, chat, clockIn()]);
    const state = { value: room({}) };
    const watchers = [];
    const errors = [];
    const mounts = [];
    const store = { get: () => state.value, watch: (select, fn) => { const w = { select, fn }; watchers.push(w); return () => watchers.splice(watchers.indexOf(w), 1); } };
    const std = {
        h, preact: { Component }, screen: { view: o.view || "TeamManagement" }, log: { error: (e) => errors.push(e) },
        ui: { mount: (area) => { mounts.push(area); return { remove: () => mounts.splice(mounts.indexOf(area), 1) }; } },
        game: { data: o.data, require: (id) => (o.modules && o.modules[id] ? Promise.resolve(o.modules[id]) : id.endsWith("Header") ? (o.noHeader ? Promise.reject(new Error("gone")) : Promise.resolve(g)) : Promise.resolve(id.endsWith("Navigation") ? g.nav : g.data)) },
    };
    const stop = hub.mount(std, store);
    const push = (s) => { state.value = s; watchers.slice().forEach((w) => w.fn(w.select(s))); };
    return { g, hub, stop, watchers, errors, mounts, push, Kit, Motion, Native };
}
const settle = () => new Promise((r) => setImmediate(r));
const statusBar = (s, props) => s.Native.calls.draw(props || {}, h("div", null, h("i"))).children;

test("the line joins the game's status bar, and leaving the room takes everything back", async () => {
    const g = game();
    const set = g.nav.set;
    const s = start(g);
    await settle();
    same(s.Native.calls.wrapped, ["project/modules/teamManagement/TeamManagementStatusBar", "TeamManagementStatusBar"]);
    assert.equal(statusBar(s).length, 2);
    assert.equal(statusBar(s)[1].attributes.key, "mp-hub");
    assert.equal(statusBar(s, { modifiers: "preseason" }).length, 1, "the bar of another screen stays the game's");
    assert.equal(statusBar(s, { options: true }).length, 1);
    assert.equal(g.data.screens.length, 3);
    s.stop();
    s.stop();
    assert.equal(s.Native.calls.removed, 1);
    assert.equal(g.nav.set, set);
    assert.equal(g.data.screens.length, 2);
    same(Object.keys(g.data.screensLUT), ["1", "3"]);
    assert.equal(g.callbacks.length, 0);
    assert.equal(s.Kit.calls.released, 1);
    same(s.errors, []);
});

test("the label over the room's own tab stays on one line, and every other tab stays the game's", async () => {
    const g = game();
    const s = start(g);
    await settle();
    const { id, spec } = s.Native.calls.tab;
    assert.equal(id, "project/components/NavTab");
    assert.equal(spec.inner, true, "the class that draws, not the one that only handles the focus");
    const label = g.data.screensLUT[s.hub.SCREEN].label;
    assert.equal(label, "Multiplayer Career");
    assert.equal(spec.when({ label }), true);
    for (const other of ["[HOME]", "[FINANCES]", "", undefined])
        assert.equal(spec.when({ label: other }), false);
    assert.equal(spec.render(h("div", { className: "NavTab_root last" })).attributes.className, "NavTab_root last mp-hub-tab");
    s.stop();

    const css = fs.readFileSync(path.join(mp, "hub.css"), "utf8");
    const rules = css.split("\n").filter((l) => /NavTab_/.test(l));
    assert.equal(rules.length, 2);
    assert.ok(rules.every((l) => l.startsWith(".mp-hub-tab ")), "no rule reaches the game's other labels");
    assert.match(rules[1], /white-space: nowrap/);
    const [, left, width] = rules[0].match(/left: (-?\d+)%; width: (\d+)%/).map(Number);
    assert.equal(left, (100 - width) / 2, "the label stands in the middle of its tab");
});

test("nothing is changed when the room is left before the game's modules arrive, or in another view", async () => {
    const g = game();
    const early = start(g);
    early.stop();
    await settle();
    assert.equal(g.data.screens.length, 2);
    assert.equal(early.Native.calls.removed, 1);
    const s = start(g, { view: "RaceWeekend" });
    await settle();
    assert.equal(s.Native.calls.wrapped, undefined);
    assert.equal(s.Kit.calls.used, 0);
});

test("without the game's status bar there is no line, without its header there is no tab", async () => {
    const g = game();
    const s = start(g, { noStatusBar: true, noHeader: true });
    await settle();
    same(s.mounts, []);
    assert.equal(g.data.screens.length, 2);
    assert.equal(s.errors.length, 1);
    s.stop();
    same(s.mounts, []);
});

test("the line is drawn again once the kit's logos are there, and not after it is gone", async () => {
    const s = start(game());
    await settle();
    const line = () => statusBar(s)[1];
    const there = draw(line());
    const gone = draw(line());
    gone.c.componentWillUnmount();
    const before = [there.c.updates || 0, gone.c.updates || 0];
    await settle();
    same([there.c.updates || 0, gone.c.updates || 0], [before[0] + 1, before[1]]);
    s.stop();
});

test("the line is drawn only where the game leaves its corner free", async () => {
    const g = game();
    const s = start(g);
    assert.equal(statusBar(s).length, 1, "nothing before the screen is known");
    await settle();
    assert.equal(statusBar(s).length, 2);
    g.nav.set(73);
    assert.equal(statusBar(s).length, 2);
    g.nav.set(3);
    assert.equal(statusBar(s).length, 1);
    s.stop();
});

test("the page opens as a screen, the game keeps its own place, and every way back works", async () => {
    const g = game();
    const s = start(g);
    await settle();
    g.heard.length = 0;
    g.nav.set(s.hub.SCREEN);
    g.nav.set(s.hub.SCREEN);
    same(g.heard, [s.hub.SCREEN]);
    assert.equal(statusBar(s).length, 1, "the page says it all, so the line is gone there");
    assert.equal(s.Native.calls.redraws, 2, "once for the first screen, once for the page");
    assert.equal(g.nav.get(), 1, "the game's code never sees the page's id");
    g.nav.set(1);
    assert.equal(statusBar(s).length, 2);
    same(g.heard, [s.hub.SCREEN, 1], "Home leads back although the game never left it");
    g.nav.set(1);
    assert.equal(g.heard.length, 2);
    g.nav.set(s.hub.SCREEN);
    g.nav.set(3);
    assert.equal(g.heard.at(-1), 3);
    g.nav.set(s.hub.SCREEN);
    s.stop();
    assert.equal(g.heard.at(-1), 3, "leaving the room closes the page");
});

function draw(vnode, base) {
    const c = new vnode.nodeName(vnode.attributes);
    c.props = vnode.attributes;
    c.base = base || { id: "base" };
    const paint = () => {
        const tree = c.render(c.props, c.state);
        (function refs(n) {
            if (!n || typeof n !== "object") return;
            const a = n.attributes || {};
            if (typeof a.ref === "function" && typeof n.nodeName === "string") a.ref({ of: a.className });
            n.children.forEach(refs);
        })(tree);
        return tree;
    };
    let tree = paint();
    c.componentDidMount();
    return { c, get tree() { return tree; }, update() { tree = paint(); if (c.componentDidUpdate) c.componentDidUpdate(); return tree; } };
}

test("the line redraws only on a change and animates only the player who changed", async () => {
    const g = game();
    const s = start(g);
    await settle();
    const l = draw(statusBar(s)[1]);
    assert.match(text(l.tree), /Ari.*Jo.*Kim/);
    assert.doesNotMatch(text(l.tree), /Waiting for/, "the Continue button says it");
    s.Motion.seen.length = 0;
    l.update();
    same(s.Motion.seen, []);
    s.push(room({ members: [ari, ready(jo), kim] }));
    assert.match(text(l.update()), /Ready/);
    same(s.Motion.seen.map((m) => [m[0].of, m[1]]), [["StatusBar_label mp-tone-ready", "ready"]]);
    s.push({ asked: true, room: null });
    assert.equal(text(l.update()), "");
    l.c.componentWillUnmount();
    assert.equal(s.watchers.length, 0);
});

test("the page draws now, players and events", async () => {
    const g = game();
    const s = start(g);
    await settle();
    const Screen = g.data.screensLUT[s.hub.SCREEN].component;
    const screen = new Screen({}).render();
    assert.equal(screen.children[0].nodeName, g.TeamManagementHeader);
    s.push(room({ members: [ready(ari), jo], day: { date: "2026-02-23", waiting_for: ["b"], can_advance_without: true } }, { notices: [{ id: 1, text: "Jo joined.", at: 10 }] }));
    const p = draw(screen.children[1]);
    assert.match(text(p.update()), /Waiting for Jo.*3\|.*Jo.*Not ready.*1\|.*Ari.*\(you\) · Host.*Berg, Larsen.*Ready.*Room TEST01, 23 Feb 2026.*Free teams.*Latest.*Jo joined\./);
    assert.doesNotMatch(text(p.tree), /without Jo/, "going on without someone is offered in one other place");
    same(lineups.followed, [3, 1]);
    s.push(room({}));
    const plain = text(p.update());
    assert.doesNotMatch(plain, /Latest/, "no events, no heading");
    assert.match(plain, /Press I'm ready, top right/);
    p.c.componentWillUnmount();
    assert.equal(lineups.stopped > 0, true);
});

test("the page is made of the kit's panels and table, and the chat's button is there only with the chat", async () => {
    const all = (n) => (n && typeof n === "object" ? [n].concat(...n.children.map(all)) : []);
    const s = start(game());
    await settle();
    const page = draw(new s.g.data.screensLUT[s.hub.SCREEN].component({}).render().children[1]);
    const seen = all(page.update());
    const of = (n) => seen.filter((v) => v.nodeName && v.nodeName.name === n);
    same(["Panel", "Table", "InfoPanel"].map((n) => of(n).length), [1, 1, 1]);
    const rows = of("Table")[0].attributes.rows;
    same(rows.map((r) => r.mine), [true, false, false], "your own row is marked like your team in the standings");
    same(rows.map((r) => r.cells.team), [1, 3, 4]);
    assert.equal(of("SubTitle").some((v) => v.attributes.text === "Latest"), false);
    assert.equal(of("Button").length, 0);
    chat.on = true;
    const button = all(page.update()).find((v) => v.nodeName && v.nodeName.name === "Button");
    chat.on = false;
    button.attributes.onSelect();
    assert.equal(chat.opened, 1);
    page.c.componentWillUnmount();
    same(s.errors, []);
});

test("free teams and players without a team stand on the page", () => {
    const v = model.page(room({ members: [ari, jo, Object.assign({}, kim, { team: null })] }));
    same(v.free, [2, 4, 5, 6, 7, 8, 9, 10]);
    assert.equal(v.players[2].team, null);
});
