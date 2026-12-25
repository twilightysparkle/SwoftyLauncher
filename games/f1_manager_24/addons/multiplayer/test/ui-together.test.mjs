// The pages after a session belong to the room, played with the core's real std.gate and the real native.js.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";
import { focusable, nativeModule } from "./native-module.mjs";
import { Words } from "./words-module.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const mp = path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer/mp");
const core = path.join(here, "../../../core");
const h = (type, props, ...kids) => ({ nodeName: type, attributes: props || {}, children: kids.flat(9) });
const settle = () => new Promise(setImmediate);
const plain = (x) => JSON.parse(JSON.stringify(x));
const NAMES = { 2: "Race", 13: "RaceOutroCinematics", 14: "RaceReactionsCinematics", 19: "PostRaceSummary", 36: "PostPracticeSummary", 38: "PostQualifyingSummary", 47: "PostRaceSummaryPitStops" };
const ID = Object.fromEntries(Object.entries(NAMES).map(([id, name]) => [name, Number(id)]));
const TABLE = "PostRaceSummary", FILM = "RaceOutroCinematics";
const people = [{ id: "h", name: "Swofty", host: true, team: 1, connected: true }, { id: "a", name: "Ashton", team: 2, connected: true }];

function together(more) {
    return { results: true, scene: false, stage: null, screen: null, tab: null, asked: [], ready: [], may_go: false, left: [], ...more };
}
const on = (screen, more, stage = 10) => together({ stage, screen, asked: ["h", "a"], ...more });
const left = (screen, how = "pressed", stage = 10) => [{ stage, screen, how }];

async function world(me, first, opts) {
    const w = { time: 0, timers: [], game: [], told: [], said: [], answer: { ok: true }, stage: 10, ...opts };
    const globals = {
        Promise, Date: { now: () => w.time }, console, document: undefined,
        setTimeout: (fn, ms) => { const t = { fn, at: w.time + ms }; w.timers.push(t); return t; },
        clearTimeout: (t) => { w.timers = w.timers.filter((x) => x !== t); },
    };
    const engine = { trigger: (...args) => { w.game.push(args); } };
    const amd = (file, ...deps) => {
        const exports = {};
        vm.runInNewContext(fs.readFileSync(path.join(core, file), "utf8"), { ...globals, window: { engine }, define: (_d, f) => { f(null, exports, ...deps); } });
        return exports;
    };
    const log = { core: { info() {}, warn() {}, error() {} }, scoped: () => ({ warn() {}, error() {} }) };
    const trigger = amd("lib/trigger.js", log);
    w.gate = amd("std/gate.js", log, trigger, {}, {}, {}).forAddon("mp", ["race.control"]);
    const load = (file, ...deps) => {
        let made = null;
        vm.runInNewContext(fs.readFileSync(path.join(mp, file), "utf8"), { ...globals, define: (_d, f) => { made = f(...deps); } });
        return made;
    };
    const Native = nativeModule();
    w.tables = { 1: [], 2: [] };
    const Finish = { model: { championship: (_std, type) => w.tables[type] } };
    const Lane = load("together.js", Finish, { model: { gameText: (t) => t } }, Native, { leaving: (p) => { w.said.push(plain(p)); } }, Words);

    // The game's results: Continue goes through the tabs first, as in its own _PostRaceSummaryView.
    class Results {
        constructor() { this.props = {}; this.state = { viewIndex: 0, viewedTabs: [0] }; }
        onTabChange(i) { this.state.viewIndex = i; if (!this.state.viewedTabs.includes(i)) this.state.viewedTabs.push(i); this.draw(); }
        onContinue() {
            const next = [1, 2].find((i) => !this.state.viewedTabs.includes(i));
            if (next === undefined) engine.trigger("PostRaceSummaryClosed"); else this.onTabChange(next);
        }
        draw() { return this.render(this.props, this.state); }
        render() { return h("div"); }
    }
    class Film {
        constructor() { this.props = {}; this.state = {}; this.sent = false; }
        skip() { if (!this.sent) { this.sent = true; engine.trigger("SkipCinematics"); } }
        render() { return h("div", {}, h("button", { rootClassName: "RaceHighlightsCinematicsView_button", label: "[SKIP]" })); }
        label() { return this.render(this.props, this.state).children[0].attributes.label; }
    }
    const nav = { at: 2, list: [], get: () => nav.at, onChange: { add: (f) => nav.list.push(f), remove: (f) => { nav.list = nav.list.filter((x) => x !== f); } } };
    const mods = {
        "project/utils/RaceWeekendNavigation": nav, "project/data/RaceWeekendScreens": { ScreenID: NAMES },
        "project/modules/raceWeekend/PostRaceSummaryView": { PostRaceSummaryView: focusable(Results, h) },
        "project/modules/raceWeekend/RaceHighlightsCinematicsView": { RaceHighlightsCinematicsView: focusable(Film, h) },
    };
    let stages = null, watch = null;
    const state = (t, more) => ({ room: { code: "X" }, error: null, live: { me, members: people, race: { stage: w.stage, together: t } }, ...more });
    w.state = state(first);
    const std = {
        h, gate: w.gate, screen: { view: "RaceWeekend" }, log: { warn(...a) { w.warned = a; } },
        game: { require: async (id) => mods[id], data: { get: () => w.stage, watch: (_p, _n, fn) => { stages = fn; return { remove() { stages = null; } }; } } },
    };
    const store = { get: () => w.state, watch: (_s, fn) => { watch = fn; return () => { watch = null; }; } };
    w.stop = Lane.mount(std, store, { together: (a) => { w.told.push(plain(a)); return Promise.resolve(w.answer); } });
    w.go = async (name, stage) => {
        nav.at = ID[name];
        nav.list.slice().forEach((f) => f({ screenID: nav.at }));
        if (stage) { w.stage = stage; stages(stage); }
        await settle();
    };
    w.room = async (t, more) => { w.state = state(t, more); if (watch) watch(w.state); await settle(); };
    w.pass = async (ms) => {
        const end = w.time + ms;
        for (let t; (t = w.timers.filter((x) => x.at <= end).sort((a, b) => a.at - b.at)[0]);) {
            w.time = t.at;
            w.timers = w.timers.filter((x) => x !== t);
            t.fn();
        }
        w.time = end;
        await settle();
    };
    w.results = () => { const c = new Results(); c.draw(); return c; };
    w.film = () => new Film();
    w.events = () => w.game.map((a) => a[0]);
    w.trigger = (name) => engine.trigger(name);
    w.last = () => w.told[w.told.length - 1];
    await settle();
    await settle();
    return w;
}

test("the guest's page takes each tab of the host, and the player looks around in between", async () => {
    const w = await world("a", on(TABLE, { tab: 0 }));
    await w.go(TABLE);
    const page = w.results();
    await settle();
    await w.room(on(TABLE, { tab: 1 }));
    assert.equal(page.state.viewIndex, 1);
    page.onTabChange(0);
    await settle();
    assert.equal(page.state.viewIndex, 0, "the player's own look");
    await w.room(on(TABLE, { tab: 1, ready: ["h"] }));
    assert.equal(page.state.viewIndex, 0, "nothing of the host's tab changed");
    await w.room(on(TABLE, { tab: 2 }));
    assert.equal(page.state.viewIndex, 2);
    w.stop();
});

test("a guest that opens the results later starts on the host's tab", async () => {
    const w = await world("a", on(TABLE, { tab: 2, asked: ["h"] }));
    await w.go(TABLE);
    const page = w.results();
    await settle();
    assert.equal(page.state.viewIndex, 2);
});

test("the host's page tells its tab at each change and nothing twice", async () => {
    const w = await world("h", together());
    await w.go(TABLE);
    const page = w.results();
    await settle();
    page.onTabChange(1);
    await settle();
    page.draw();
    await settle();
    const tabs = w.told.map((a) => a.tab);
    assert.deepEqual(tabs.slice(-2), [0, 1]);
    assert.equal(new Set(w.told.map((a) => JSON.stringify(a))).size, w.told.length);
    await w.go("Race");
    assert.deepEqual(w.last(), {});
});

test("the host's page sends the championship once the game has it", async () => {
    const w = await world("h", together());
    await w.go(TABLE);
    const page = w.results();
    await settle();
    assert.equal("tables" in w.last(), false);
    w.tables = { 1: [[7, 50, 25, 1]], 2: [[1, 93, 43, 0]] };
    page.draw();
    await settle();
    assert.deepEqual(w.last().tables, { drivers: [[7, 50, 25, 1]], teams: [[1, 93, 43, 0]] });
    const guest = await world("a", on(TABLE));
    guest.tables = w.tables;
    await guest.go(TABLE);
    guest.results();
    await settle();
    assert.equal("tables" in guest.last(), false);
});

// Room F1-PF4ES2 on 24 December: the guest pressed Continue 3 s before the host and left the results alone.
test("a guest's Continue waits for the host's, then its game gets it once", async () => {
    const w = await world("a", on(TABLE));
    await w.go(TABLE);
    const page = w.results();
    page.onContinue();
    page.onContinue();
    assert.deepEqual(w.events(), [], "the tabs are the game's own");
    page.onContinue();
    await settle();
    assert.deepEqual(w.events(), []);
    assert.equal(w.last().pressed, true);
    assert.deepEqual(w.said.at(-1), { stage: 10, screen: TABLE, kept: true });
    await w.pass(600000);
    assert.deepEqual(w.events(), [], "the host is on this page: its player decides");
    await w.room(on(TABLE, { left: left(TABLE) }));
    assert.deepEqual(w.events(), ["PostRaceSummaryClosed"]);
    await w.room(on(TABLE, { left: left(TABLE) }));
    assert.equal(w.events().length, 1);
    page.onContinue();
    assert.equal(w.events().length, 2, "a game that did not go takes the player's own press");
});

test("a guest that never pressed goes along with the host", async () => {
    const w = await world("a", on("PostQualifyingSummary", {}, 5), { stage: 5 });
    await w.go("PostQualifyingSummary");
    await w.room(together({ left: left("PostQualifyingSummary", "pressed", 5) }));
    assert.deepEqual(w.events(), ["AdvanceToNextStage"]);
});

test("a guest that reaches the results after the host left them reads them and goes on its own", async () => {
    const w = await world("a", together({ left: left(TABLE) }));
    await w.go(TABLE);
    await w.pass(60000);
    assert.deepEqual(w.events(), []);
    w.trigger("PostRaceSummaryClosed");
    assert.deepEqual(w.events(), ["PostRaceSummaryClosed"]);
});

test("a guest whose link is gone goes on by itself, also with the room's last word saying the host is on this page", async () => {
    const pressed = async () => {
        const w = await world("a", on(TABLE), { link: { state: "live" } });
        await w.go(TABLE);
        w.trigger("PostRaceSummaryClosed");
        await settle();
        assert.deepEqual(w.events(), []);
        return w;
    };
    let w = await pressed();
    await w.room(on(TABLE), { link: { state: "closed" } });
    assert.deepEqual(w.events(), ["PostRaceSummaryClosed"], "closed");

    w = await pressed();
    await w.room(on(TABLE), { link: { state: "down" } });
    await w.pass(3000);
    await w.room(on(TABLE), { link: { state: "connecting" } });
    await w.pass(2900);
    assert.deepEqual(w.events(), []);
    await w.pass(200);
    assert.deepEqual(w.events(), ["PostRaceSummaryClosed"], "a link that tries again and again counts as down all the while");

    w = await pressed();
    await w.room(on(TABLE), { link: { state: "down" } });
    await w.pass(5000);
    await w.room(on(TABLE), { link: { state: "live" } });
    await w.pass(60000);
    assert.deepEqual(w.events(), [], "back in time, and the press still waits for the host");
    await w.room(on(null, { screen: null, stage: null, left: left(TABLE) }), { link: { state: "live" } });
    assert.deepEqual(w.events(), ["PostRaceSummaryClosed"]);

    w = await pressed();
    await w.room(on(TABLE), { link: { state: "down" } });
    await w.pass(7000);
    await w.go("PostRaceSummaryPitStops");
    w.trigger("PostRacePitStopSummaryClosed");
    await settle();
    assert.deepEqual(w.events(), ["PostRaceSummaryClosed", "PostRacePitStopSummaryClosed"], "the next page is free too");
});

test("a kept press goes to the game at once when the room, its host or the switch is gone", async () => {
    const cases = {
        "nothing shared": (w) => w.room(null), "an older module": (w) => w.room(undefined), "the switch": (w) => w.room(on(TABLE, { results: false })),
        "the room": (w) => w.room(null, { room: null, live: null }), "the page": async (w) => { w.stop(); },
        "the host": (w) => w.room(on(TABLE), { live: { me: "a", host_left: true, members: people, race: { stage: 10, together: on(TABLE) } } }),
    };
    for (const [name, gone] of Object.entries(cases)) {
        const w = await world("a", on(TABLE));
        await w.go(TABLE);
        w.trigger("PostRaceSummaryClosed");
        await settle();
        assert.deepEqual(w.events(), [], name);
        await gone(w);
        assert.deepEqual(w.events(), ["PostRaceSummaryClosed"], name);
    }
});

test("a launcher that says nothing frees the page after 6 s, and one that comes back in time does not", async () => {
    const w = await world("a", on(TABLE));
    await w.go(TABLE);
    w.trigger("PostRaceSummaryClosed");
    await settle();
    await w.room(on(TABLE), { error: "The launcher isn't answering" });
    await w.pass(5000);
    await w.room(on(TABLE));
    await w.pass(20000);
    assert.deepEqual(w.events(), []);
    await w.room(on(TABLE), { error: "The launcher isn't answering" });
    await w.pass(6000);
    assert.deepEqual(w.events(), ["PostRaceSummaryClosed"]);
});

test("a room that refuses the press leaves it to the player", async () => {
    const w = await world("a", on(TABLE));
    await w.go(TABLE);
    w.answer = { ok: false, reason: "no" };
    w.trigger("PostRaceSummaryClosed");
    await settle();
    await settle();
    assert.deepEqual(w.events(), ["PostRaceSummaryClosed"]);
});

test("a guest waits 45 s at most for a host that is not on that page", async () => {
    const w = await world("a", together());
    await w.go(TABLE);
    w.trigger("PostRaceSummaryClosed");
    await settle();
    await w.pass(44000);
    assert.deepEqual(w.events(), []);
    await w.pass(1000);
    assert.deepEqual(w.events(), ["PostRaceSummaryClosed"]);
});

test("a page the host never shows is the guest's own", async () => {
    for (const t of [on("PostRaceSummaryPitStops")]) {
        const w = await world("a", t);
        await w.go(TABLE);
        w.trigger("PostRaceSummaryClosed");
        assert.deepEqual(w.events(), ["PostRaceSummaryClosed"]);
    }
    const w = await world("a", together());
    w.stage = 11;
    await w.room(together());
    w.stage = 10;
    await w.go(TABLE);
    w.trigger("PostRaceSummaryClosed");
    assert.deepEqual(w.events(), ["PostRaceSummaryClosed"], "the host's weekend is further on");
});

test("the host's Continue waits for the guest, and a second press after the wait goes on without it", async () => {
    const w = await world("h", on(TABLE));
    await w.go(TABLE);
    w.trigger("PostRaceSummaryClosed");
    await settle();
    assert.deepEqual(w.events(), []);
    await w.room(on(TABLE, { ready: ["h"] }));
    w.trigger("PostRaceSummaryClosed");
    await settle();
    assert.ok(w.told.every((a) => !a.alone), "not before the wait is over");
    await w.room(on(TABLE, { ready: ["h"], may_go: true }));
    w.trigger("PostRaceSummaryClosed");
    await settle();
    assert.equal(w.last().alone, true);
    await w.room(on(TABLE, { left: left(TABLE) }));
    assert.deepEqual(w.events(), ["PostRaceSummaryClosed"]);
});

test("a host with nobody on its page goes on at once", async () => {
    const w = await world("h", on(TABLE, { asked: ["h"] }));
    await w.go(TABLE);
    w.trigger("PostRaceSummaryClosed");
    assert.deepEqual(w.events(), ["PostRaceSummaryClosed"]);
    await settle();
    assert.equal(w.last().pressed, true, "the others hear that it left");
});

test("only the host's skip ends a film, and a guest's own says who it waits for", async () => {
    const w = await world("a", on(FILM, { asked: [] }));
    await w.go(FILM);
    const film = w.film();
    assert.equal(film.label(), "[SKIP]");
    film.skip();
    await settle();
    assert.deepEqual(w.events(), []);
    assert.equal(film.label(), "Waiting for Swofty");
    assert.equal(w.said.at(-1) ?? null, null, "the words of Continue are not a film's");
    await w.room(on(FILM, { left: left(FILM) }));
    assert.deepEqual(w.events(), ["SkipCinematics"]);
    assert.equal(film.label(), "[SKIP]");

    const host = await world("h", on(FILM, { asked: [] }));
    await host.go(FILM);
    host.film().skip();
    assert.deepEqual(host.events(), ["SkipCinematics"], "the host is never held");
});

test("a film the host left ends as soon as it opens, by a skip or by itself", async () => {
    for (const how of ["pressed", "ended"]) {
        const w = await world("a", on(TABLE, { left: left(FILM, how) }));
        await w.go(FILM);
        assert.deepEqual(w.events(), ["SkipCinematics"], how);
        await w.go("RaceReactionsCinematics");
        assert.equal(w.events().length, 1, "the next film is another one");
    }
});

test("a kept skip belongs to its film, also when the game moves its stage on", async () => {
    const w = await world("a", on(FILM, { asked: [] }, 9), { stage: 9 });
    await w.go(FILM);
    w.trigger("SkipCinematics");
    await settle();
    await w.go(FILM, 10);
    await w.room(on(FILM, { asked: [], left: left(FILM) }));
    assert.deepEqual(w.events(), ["SkipCinematics"]);

    const next = await world("a", on(FILM, { asked: [] }));
    await next.go(FILM);
    next.trigger("SkipCinematics");
    await settle();
    await next.go(TABLE);
    await next.room(null);
    assert.deepEqual(next.events(), [], "the film ended meanwhile");
});

test("without the room, or on a page of the game that isn't shared, every press is the game's", async () => {
    for (const t of [undefined, null]) {
        const w = await world("a", t);
        await w.go(TABLE);
        w.trigger("PostRaceSummaryClosed");
        await settle();
        assert.deepEqual([w.events(), w.told], [["PostRaceSummaryClosed"], []]);
    }
    const w = await world("a", on(TABLE));
    w.trigger("AdvanceToNextStage");
    assert.deepEqual(w.events(), ["AdvanceToNextStage"]);
});

test("the words of Continue", () => {
    const says = (me, t, kept, next, all = people) => {
        const members = all, mine = members.find((m) => m.id === me);
        return plain(Words.leaving({ me: mine, isHost: !!mine.host, host: members[0], members, race: { together: t } }, { stage: 10, screen: TABLE, kept }, next));
    };
    assert.deepEqual(says("a", on(TABLE), false, "Qualifying 2"), { label: "Continue, 0 of 2", subLabel: "Next is Qualifying 2" });
    assert.deepEqual(says("a", on(TABLE, { ready: ["h"] }), false, "Qualifying 2"), { label: "Continue, 1 of 2", subLabel: "Swofty waits for you" });
    assert.deepEqual(says("a", on(TABLE), true), { label: "Ready, 1 of 2", subLabel: "Waiting for Swofty", disabled: true });
    assert.deepEqual(says("a", together(), true), { label: "Ready", subLabel: "Waiting for Swofty", disabled: true });
    assert.deepEqual(says("h", on(TABLE), true), { label: "Ready, 1 of 2", subLabel: "Waiting for Ashton", disabled: true });
    assert.deepEqual(says("h", on(TABLE, { may_go: true }), true), { label: "Go on without Ashton", subLabel: "Waiting for Ashton" });
    const long = people.map((m) => (m.host ? m : { ...m, name: "WWWWWWWWWWWWWWWWWWWW" }));
    assert.equal(says("h", on(TABLE, { may_go: true }), true, null, long).label, "Go on");
    assert.equal(says("h", on(TABLE, { asked: ["h"] }), false), null);
    assert.equal(says("a", null, false), null);
    assert.equal(says("a", on(TABLE, { results: false }), false), null);
});

test("std.gate.page: only true keeps a press, and the end of a hold gives it back", async () => {
    const w = await world("h", null, {});
    w.stop();
    w.game.length = 0;
    let keep = true;
    const hold = w.gate.page("SkipCinematics", () => keep);
    w.trigger("SkipCinematics");
    assert.deepEqual([w.events(), hold.kept], [[], true]);
    hold.drop();
    hold.remove();
    assert.deepEqual(w.events(), []);
    const again = w.gate.page("SkipCinematics", () => { throw new Error("x"); });
    w.trigger("SkipCinematics");
    assert.equal(w.events().length, 1, "a listener that fails keeps nothing");
    again.remove();
    keep = true;
    const third = w.gate.page("SkipCinematics", () => keep);
    w.trigger("SkipCinematics");
    third.remove();
    third.remove();
    assert.equal(w.events().length, 2);
    assert.throws(() => w.gate.page("PreSessionClosed", () => true));
});
