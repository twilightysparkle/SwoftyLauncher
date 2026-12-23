import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";
import { Note } from "./note-module.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const source = fs.readFileSync(path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer/mp/news.js"), "utf8");
const START = 1_800_000_000_000;

// A room of Hana (host) and Ari (this player) with a clock of its own.
async function world({ me = "b", view = "TeamManagement", session = null, tell = false, options = {}, notices = [], shows = [] } = {}) {
    let now = START;
    let serial = 0;
    const jobs = new Map();
    const later = (fn, ms, every) => { const id = ++serial; jobs.set(id, { fn, at: now + ms, every }); return id; };
    const handle = (id) => ({ remove: () => jobs.delete(id) });
    class FakeDate extends Date { static now() { return now; } }
    const queued = [];
    const Tell = { say: (args) => { if (tell) queued.push(args); return tell; } };
    let module = null;
    vm.runInNewContext(source, { define: (_d, f) => { module = f(Tell, Note); }, Date: FakeDate, Promise, setTimeout: (f, ms) => later(f, ms), clearTimeout: (id) => jobs.delete(id) });
    const told = [];
    const line = (args) => args[0] + " | " + args[4].description;
    const members = [{ id: "a", name: "Hana", host: true, connected: true, ping_ms: 20 }, { id: "b", name: "Ari", connected: true }, { id: "c", name: "Bea", connected: true, ping_ms: 30 }];
    const state = { room: { code: "F1-T3ST42" }, notices, topics: [], chat: null, live: { me, members, race: session ? { session } : null } };
    const watchers = [];
    const listeners = new Set();
    const saved = { ...options };
    let chats = 0;
    const store = {
        get: () => state,
        watch: (key, fn, o) => { const w = { key, fn }; watchers.push(w); if (o && o.now) fn(state[key]); return () => watchers.splice(watchers.indexOf(w), 1); },
        on: (_n, fn) => { listeners.add(fn); return () => listeners.delete(fn); },
        openChat: () => { chats += 1; return () => { chats -= 1; }; },
    };
    const std = {
        screen: { view }, log: { warn() {} }, shows: (id) => shows.includes(id),
        option: (k, d) => (k in saved ? saved[k] : d), setOption: (k, v) => { saved[k] = v; },
        every: (ms, fn) => handle(later(fn, ms, ms)), after: (ms, fn) => handle(later(fn, ms)),
        game: { require: () => Promise.resolve({ show: (...a) => told.push(line(a)) }) },
    };
    const undo = module.mount(std, store);
    await new Promise(setImmediate);
    const change = (fn) => {
        const next = JSON.parse(JSON.stringify(state));
        fn(next);
        for (const k of ["live", "chat"]) {
            const is = JSON.stringify(next[k]) !== JSON.stringify(state[k]);
            state[k] = next[k];
            if (is)
                watchers.filter((w) => w.key === k).forEach((w) => w.fn(state[k]));
        }
    };
    return {
        state, told, queued, module, undo, saved, change, jobs, chats: () => chats, listeners, watchers, line, now: () => now,
        run(ms) {
            const end = now + ms;
            for (;;) {
                const due = [...jobs].filter(([, j]) => j.at <= end).sort((a, b) => a[1].at - b[1].at)[0];
                if (!due)
                    break;
                now = Math.max(now, due[1].at);
                if (due[1].every) due[1].at += due[1].every; else jobs.delete(due[0]);
                due[1].fn();
            }
            now = end;
        },
        notice(kind, text, info) { [...listeners].forEach((f) => f({ id: String(++serial), kind, text, at: now / 1000 }, info || {})); },
        say(...lines) { change((s) => { s.chat = { ready: true, lines: (s.chat ? s.chat.lines : []).concat(lines) }; }); },
    };
}

test("every kind of notice the room can send is told, or a screen says it", async () => {
    const w = await world();
    const live = { me: "b", members: [{ id: "a", host: true }, { id: "b" }], race: null };
    for (const kind of ["member", "info", "host", "paused", "parts", "addons", "signing", "deadline_near", "deadline", "blocked", "order_refused", "stuck", "host_edit", "career", "advanced", "deal", "race_control", "race", "new_kind"])
        assert.ok(w.module.model.fromNotice({ kind, text: "Something happened." }, live), kind);
    const on = { ...live, race: { session: "race" } };
    for (const kind of ["race", "order_refused", "stuck"])
        assert.equal(w.module.model.fromNotice({ kind, text: "x" }, on), null, kind + " is on the line during a session");
    const stuck = (more) => w.module.model.fromNotice({ kind: "stuck", text: "x" }, { ...live, older: {}, ...more });
    assert.equal(stuck({ me: "a" }), null, "the message box asks the host");
    assert.ok(stuck({}), "a guest is asked nothing");
    assert.ok(stuck({ me: "a", race: { session: null } }), "in a race weekend nobody is asked");
    assert.equal(w.module.model.fromNotice({ kind: "advanced", text: "x" }, { ...live, me: "a" }), null, "the host did it");
});

test("what repeats is told once, and what belongs together in one notification", async () => {
    const w = await world();
    for (let i = 0; i < 5; i++)
        w.notice("paused", i % 2 ? "The room waits for Bea: their game has no race.read." : "Bea's game has what the room needs again.");
    w.notice("host_edit", "The host's game kept its own staff from your day.");
    w.notice("host_edit", "The host's game kept its own staff from your day.");
    w.notice("host_edit", "Your day came late.");
    w.run(30000);
    assert.deepEqual(w.told, ["The room | Bea's game has what the room needs again.", "Your career changed | The host's game kept its own staff from your day. Your day came late."]);
    w.notice("host_edit", "Your day came late.");
    w.run(10000);
    assert.equal(w.told.length, 3, "the joined one was another text");
    w.notice("host_edit", "Your day came late.");
    w.run(10000);
    assert.equal(w.told.length, 3);
});

test("a long notice is told whole, one part after the other", async () => {
    const w = await world();
    const text = "The host has been gone for 5 minutes, so Continue works in your game again. When the host is back, their career replaces the days you play alone. If the host opens the room again, join it with its new code.";
    w.notice("host", text);
    w.run(2000);
    assert.equal(w.told.length, 1);
    w.run(40000);
    assert.equal(w.told.map((t) => t.split(" | ")[1]).join(" "), text);
    assert.ok(w.told.every((t) => Note.clip("The host", t.split(" | ")[1]) === t.split(" | ")[1]));
});

test("players who go, come back or can't play are named; the newest of a player counts", async () => {
    const w = await world();
    const bea = (fn) => w.change((s) => fn(s.live.members[2]));
    bea((m) => { m.connected = false; });
    bea((m) => { m.connected = true; });
    w.run(10000);
    bea((m) => { m.blocked = "the track is missing"; });
    w.run(10000);
    w.change((s) => { s.live.members.pop(); });
    w.run(10000);
    w.change((s) => { s.live.members[0].connected = false; });
    w.run(10000);
    assert.deepEqual(w.told, ["Players | Bea is back.", "Players | Bea can't play: the track is missing.", "Players | Bea left the room."], "the host is the connection line's");
});

test("a slow connection is told after 20 seconds, and not again for five minutes", async () => {
    const w = await world();
    w.change((s) => { s.live.members[2].ping_ms = 412; });
    w.run(15000);
    assert.deepEqual(w.told, []);
    w.run(60000);
    assert.deepEqual(w.told, ["Players | Bea has a slow connection (412 ms)."]);
    w.run(300000);
    assert.equal(w.told.length, 2);
});

test("a guest hears of an order that got no answer, once; the host never", async () => {
    for (const [me, count] of [["b", 1], ["a", 0]]) {
        const w = await world({ me, session: "race", view: "RaceWeekend" });
        w.change((s) => { s.live.race.orders = [{ id: 1, car: 19, command: "pit_request", state: "sent", at: START }, { id: 2, car: 18, command: "pace", state: "ok", at: START }]; });
        w.run(14000);
        assert.deepEqual(w.told, []);
        w.run(60000);
        assert.equal(w.told.length, count);
        if (count)
            assert.match(w.told[0], /^Pit stop, car 2 \| No answer from the host's game/);
    }
});

test("a refused order reads as the game's own words", async () => {
    const { fromNotice } = (await world()).module.model;
    const live = { me: "b", members: [{ id: "b" }] };
    const say = (text) => fromNotice({ kind: "order_refused", text }, live).text;
    assert.equal(say("The host's game refused your pit_request order: car 19: It is in the pit lane."), "Pit stop, car 2: It is in the pit lane.");
    assert.equal(say("The host's game refused your go_back order: the room can change its day only between days"), "The day stays as it is: the room can change its day only between days");
});

test("room messages: new ones of others, joined for each player; own, muted and old ones not", async () => {
    const w = await world({ options: { chat_muted: JSON.stringify([{ id: "c", name: "Bea" }]) } });
    assert.equal(w.chats(), 1);
    const line = (id, member, name, body) => ({ id, member, name, body });
    w.say(line(1, "a", "Hana", "old"));
    w.say(line(2, "a", "Hana", "Ready?"), line(3, "a", "Hana", "Box, box"), line(4, "b", "Ari", "mine"), line(5, "c", "Bea", "muted"));
    w.run(10000);
    assert.deepEqual(w.told, ["Hana, 2 messages | Box, box"]);
    w.undo();
    assert.deepEqual([w.chats(), w.jobs.size, w.listeners.size, w.watchers.length], [0, 0, 0, 0]);
});

test("room messages stay away during a session when the player turned them off", async () => {
    const w = await world({ session: "race", options: { chat_live: false } });
    w.say();
    w.say({ id: 2, member: "a", name: "Hana", body: "Hi" });
    w.run(10000);
    assert.deepEqual(w.told, []);
});

test("in a race weekend the notifications wait in the room's one queue", async () => {
    const w = await world({ view: "RaceWeekend", tell: true });
    w.notice("signing", "Bea signed a driver.");
    w.run(5000);
    assert.deepEqual([w.told, w.queued.map(w.line)], [[], ["Driver market | Bea signed a driver."]]);
});

test("what came while the next view loaded is told there, and what was told isn't again", async () => {
    const at = START / 1000;
    const notices = [{ id: "3", kind: "info", text: "New.", at: at - 20 }, { id: "2", kind: "info", text: "Told.", at: at - 40 }];
    const w = await world({ notices, options: { news_seen: "F1-T3ST42 " + (at - 40) } });
    w.run(10000);
    assert.deepEqual(w.told, ["The room | New."]);
    assert.equal(w.saved.news_seen, "F1-T3ST42 " + (at - 20));
    for (const options of [{}, { news_seen: "F1-0THER1 5" }]) {
        const first = await world({ notices, options });
        first.run(10000);
        assert.deepEqual(first.told, [], "the first view of a room tells nothing old");
    }
});

test("it steps back where one of the room's own screens says it", async () => {
    const w = await world({ shows: ["inbox", "chat", "orders"] });
    w.notice("info", "x");
    w.change((s) => { s.live.members[2].connected = false; });
    w.say();
    w.say({ id: 2, member: "a", name: "Hana", body: "Hi" });
    w.run(10000);
    assert.deepEqual([w.told, w.chats()], [[], 0]);
});

test("a name the game's notification has no letters for leaves no boxes", async () => {
    const { shown } = (await world()).module.model;
    assert.deepEqual({ ...shown({ group: "chat-x", title: "Юля", text: "привет" }) }, { title: "Room message", text: "Read it on the room page in the launcher." });
    assert.doesNotMatch(shown({ group: "player-x", title: "Players", text: "Юля left the room." }).text, /[^\u0020-\u007e]/);
});

test("the host's choice for a session is no race control message, also when its topic comes later", async () => {
    const w = await world();
    const topic = (text, weekend) => { w.state.topics = w.state.topics.concat({ id: w.state.topics.length, topic: "racecontrol.fia", body: { text, weekend } }); };
    topic("Hana sets up for  Practice 1", { id: "1", stage: 1, choice: "manage" });
    w.notice("race_control", "FIA: Hana sets up for Practice 1");
    w.notice("race_control", "FIA: Hana simulates Practice 2");
    w.run(300);
    topic("Hana simulates Practice 2", { id: "2", stage: 2, choice: "simulate" });
    topic("Car 14 is under investigation");
    w.notice("race_control", "FIA: Car 14 is under investigation");
    w.run(20000);
    assert.deepEqual(w.told, ["Race control | FIA: Car 14 is under investigation"]);
    w.notice("race_control", "FIA: Late");
    w.undo();
    assert.equal(w.jobs.size, 0);
});

test("a name or message in square brackets is no key of the game's texts", async () => {
    const w = await world();
    w.say();
    w.say({ id: 2, member: "a", name: "[ABC] Hana", body: "[TODAY]" });
    w.run(10000);
    assert.deepEqual(w.told, ["(ABC) Hana | (TODAY)"]);
    assert.ok(w.module.show({ title: "[X", body: "a [b" }));
    w.run(20000);
    assert.equal(w.told[1], "(X | a (b");
});

test("a notice that comes now is told, however far this PC's clock is from the room's", async () => {
    for (const off of [-3600, 45, 3600]) {
        const w = await world();
        [...w.listeners].forEach((f) => f({ id: "n1", kind: "info", text: "New.", at: START / 1000 - off }, { old: off > 10 }));
        w.run(10000);
        [...w.listeners].forEach((f) => f({ id: "n2", kind: "info", text: "Another room's.", at: START / 1000 - off }, { old: true, first: true }));
        w.run(10000);
        assert.deepEqual(w.told, ["The room | New."], String(off));
    }
});
