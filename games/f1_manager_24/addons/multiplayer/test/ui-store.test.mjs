import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import "./preview/client.js";

globalThis.document = {};
const here = path.dirname(fileURLToPath(import.meta.url));
const addon = path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer");
const read = (f) => fs.readFileSync(path.join(addon, f), "utf8");
const load = (f) => { let m = null; new Function("define", read(f))((_deps, make) => { m = make(); }); return m; };
const main = read("main.js");
const Store = load("mp/store.js");
const M = Store.model;
const room = (name) => JSON.parse(fs.readFileSync(path.join(here, "rooms", name + ".json"), "utf8"));
const names = fs.readdirSync(path.join(here, "rooms")).map((f) => f.replace(".json", ""));
const settle = () => new Promise((r) => setTimeout(r, 5));

function open(name, change) {
    const r = typeof name === "string" ? room(name) : name;
    if (change) change(r);
    const p = RoomPreview.open(main, r, { every: () => {} });
    p.client.rc = load("racecontrol.js").mount({}, { host: false, document: null,
        send: (topic, body) => p.client.socket.call("topic", { topic, body }).then((x) => x.status === "ok" ? {} : { error: x.reason }),
        read: (n, b) => p.client.socket.call(n, b) });
    const clock = { ms: r.now * 1000 };
    const store = Store.create(p.client, { now: () => clock.ms });
    return { ...p, store, clock, room: r };
}

const next = (doc, change) => { const d = JSON.parse(JSON.stringify(doc)); change(d); return d; };

test("every made-up room opens, is frozen, and has one situation", () => {
    const want = { "no-launcher": "no_launcher", asking: "asking", "no-room": "no_room", "choosing-teams": "no_career", "waiting-career": "no_career",
        "not-live-host": "not_live", "days-running": "advancing", "days-working": "working", "host-waiting": "ready", "guest-waiting": "ready",
        "session-start-host": "session_start", practice: "session", qualifying: "session", race: "session", "paused-host": "paused", finish: "session",
        results: "working", "connection-lost": "reconnecting", "room-closed": "closed", "host-gone": "host_left", "missing-data": "working" };
    for (const name of names) {
        const { store } = open(name);
        const s = store.get();
        assert.ok(Object.isFrozen(s) && (!s.live || Object.isFrozen(s.live.members[0])), name);
        if (want[name]) assert.equal(M.situation(s), want[name], name);
        for (const fn of [M.me, M.host, M.isHost, M.isSpectator, M.waitingFor, M.gate, M.day, M.race]) fn(s);
        store.advanceLeft(); store.gateLeft(); store.momentOn(); store.stop();
    }
});

test("a watcher hears only the part it reads, once per change", () => {
    const { client, store, room: r } = open("days-working");
    const day = [], ready = [], all = [];
    store.watch("live.day", (v) => day.push(v));
    store.watch((s) => M.members(s).filter((m) => m.ready).map((m) => m.id), (v, before) => ready.push([v, before]));
    store.watch("", () => all.push(1));
    client.take(next(r.doc, () => {}), true);
    assert.equal(all.length, 0, "the same document wakes nobody");
    client.take(next(r.doc, (d) => { d.live.members[1].ready = true; }), true);
    assert.deepEqual(ready, [[["u-ash"], []]]);
    assert.equal(day.length, 0);
    assert.equal(all.length, 1);
});

test("an unchanged part keeps its identity", () => {
    const { client, store, room: r } = open("days-working");
    const before = store.get();
    client.take(next(r.doc, (d) => { d.live.day.advancing = true; }), true);
    assert.notEqual(store.get(), before);
    assert.equal(store.get().live.members, before.live.members);
    assert.throws(() => { "use strict"; store.get().live.day.advancing = false; }, TypeError);
});

test("a failing watcher or selector stops nobody else, and an unsubscribed one hears nothing", () => {
    const { client, store, room: r } = open("days-working");
    const heard = [];
    store.watch("live.day", () => { throw new Error("broken lane"); });
    store.watch((s) => { if (s.live.day.advancing) throw new Error("broken selector"); return 1; }, () => {});
    const off = store.watch("live.day", () => heard.push("off"));
    store.watch("live.day", () => heard.push("on"));
    off();
    client.take(next(r.doc, (d) => { d.live.day.advancing = true; }), true);
    assert.deepEqual(heard, ["on"]);
});

test("actions go through the client and answer ok or the reason", async () => {
    const good = open("race");
    assert.deepEqual(await good.store.act.rate({ rate: 4 }), { ok: true, reason: null });
    assert.deepEqual(good.sent, [{ method: "rate", args: { rate: 4 } }]);
    const bad = open("refused");
    assert.deepEqual(await bad.store.act.advance({ without: ["u-sky"] }), { ok: false, reason: "The room refused it." });
    const busy = open("race");
    const seen = [];
    busy.store.watch("busy", (v) => seen.push(v));
    const first = busy.store.act.ready();
    assert.equal((await busy.store.act.rate({ rate: 2 })).ok, false, "one action at a time");
    assert.equal((await first).ok, true);
    assert.deepEqual(seen, ["ready", null]);
});

test("topics arrive once, old ones are marked, and a new room starts empty", () => {
    const { client, store, socket, room: r } = open("deals");
    const heard = [];
    store.on("topic", (t, o) => heard.push([t.id, o.old]));
    assert.equal(store.get().topics.length, 4);
    socket.emit("topic", { id: 99, topic: "deals.offer", from: "Ash", at: 1, body: { id: 9 } });
    client.take(r.doc, true);
    assert.deepEqual(heard, [[99, false]]);
    client.take(next(r.doc, (d) => { d.room.code = "F1-0THER1"; d.topics = []; }), true);
    assert.equal(store.get().topics.length, 0);
});

test("notices tell what is new", () => {
    const { store, socket, room: r } = open("days-working");
    const heard = [];
    store.on("notice", (n, o) => heard.push([n.id, o.old]));
    socket.emit("notice", { id: 1, kind: "member", text: "now", at: r.now });
    socket.emit("notice", { id: 2, kind: "member", text: "long ago", at: r.now - 600 });
    socket.emit("notice", { id: 1, kind: "member", text: "again", at: r.now });
    assert.deepEqual(heard, [[1, false], [2, true]]);
});

test("deals and stewards send the topics main.js sends", async () => {
    const d = open("deals");
    await d.store.act.answerDeal({ id: 1, answer: "accept" });
    assert.deepEqual(d.sent.pop(), { method: "topic", args: { topic: "deals.accept", body: { id: 1 } } });
    assert.equal((await d.store.act.answerDeal({ id: 1, answer: "maybe" })).ok, false);
    const count = d.sent.length;
    for (const id of [2, 3, 404])
        for (const name of ["accept", "counter"])
            assert.match((await d.store.act.topic({ topic: "deals." + name, body: { id, terms: {} } })).reason, /isn't available yet/, name + " " + id);
    for (const kind of ["design", "engine_supply", "new_kind"])
        assert.equal((await d.store.act.topic({ topic: "deals.offer", body: { ref: 1, with: "u-ash", kind, terms: {} } })).ok, false, "offer " + kind);
    assert.equal(d.sent.length, count, "no design copy and no engine supply leaves the page");
    for (const kind of ["loan", "reserve_loan", "swap", "hire"])
        assert.equal((await d.store.act.topic({ topic: "deals.offer", body: { ref: 1, with: "u-ash", kind, terms: {} } })).ok, true, "offer " + kind);
    assert.equal((await d.store.act.answerDeal({ id: 2, answer: "decline" })).ok, true, "but it can be declined");
    const s = open("stewards");
    assert.deepEqual(s.store.get().racecontrol.strikes, { 920: 2 });
    assert.equal((await s.store.act.decide({ id: 5, sender: "Ash", decision: "lap_deleted", amount: 5, race: 77, driver: 902 })).ok, true);
    assert.deepEqual(s.sent.pop().args.body, { report: 5, car: null, decision: "lap_deleted", race: 77, driver: 902, lap: 5 });
    const before = s.sent.length;
    for (const decision of ["time_penalty", "drive_through", "stop_go", "position_drop", "disqualified", "something_new", undefined]) {
        const body = { report: 5, car: 3, decision, race: 77, driver: 902, seconds: 5, grid_places: 3 };
        assert.equal((await s.store.act.topic({ topic: "racecontrol.decision", body })).ok, false, "topic " + decision);
        assert.equal((await s.store.act.decide({ id: 5, sender: "Ash", decision, amount: 5, race: 77, driver: 902 })).ok, false, "decide " + decision);
    }
    assert.equal(s.sent.length, before, "no penalty leaves the page");
    assert.equal((await s.store.act.topic({ topic: "racecontrol.decision", body: { report: 5, car: 3, decision: "warning" } })).ok, true);
});

test("the chat is read only while someone has it open, on the client's own tick", async () => {
    const { client, store, clock } = open("chat");
    let reads = 0;
    const xhr = client.xhr;
    client.xhr = function (m, p, b) { if (p === "/chat") reads += 1; return xhr.call(client, m, p, b); };
    client.tick(); await settle();
    assert.equal(reads, 0);
    const close = store.openChat();
    await settle();
    assert.equal(store.get().chat.lines.length, 4);
    client.tick(); await settle();
    assert.equal(reads, 1, "not before two seconds");
    clock.ms += 2000; client.tick(); await settle();
    assert.equal(reads, 2);
    close();
    clock.ms += 5000; client.tick(); await settle();
    assert.equal(reads, 2);
});

test("a chat request that never ends holds the next one back only for a while, and its late answer changes nothing", async () => {
    const { client, store, clock } = open("chat");
    const xhr = client.xhr, asked = [];
    client.xhr = function (m, p, b) { return p === "/chat" ? new Promise((done) => asked.push(done)) : xhr.call(client, m, p, b); };
    store.openChat();
    clock.ms += 10000; client.tick(); await settle();
    assert.equal(asked.length, 1, "one at a time");
    clock.ms += 6000; client.tick(); await settle();
    assert.equal(asked.length, 2, "given up");
    asked[1]({ doc: { lines: [{ id: "c9", body: "new" }], ready: true } }); await settle();
    asked[0]({ doc: { lines: [], ready: false } }); await settle();
    assert.equal(store.get().chat.lines[0].body, "new");
    assert.equal(store.get().chat.ready, true);
});

test("a chat that never gets ready says so, and a new try starts at once", async () => {
    const { client, store, clock } = open("chat");
    const xhr = client.xhr;
    let reads = 0, doc = { lines: [], ready: false, error: null };
    client.xhr = function (m, p, b) { if (p !== "/chat") return xhr.call(client, m, p, b); reads += 1; return Promise.resolve({ doc }); };
    store.openChat(); await settle();
    assert.equal(store.get().chat.error, null, "a first moment is not a fault");
    clock.ms += 12000; client.tick(); await settle();
    assert.match(store.get().chat.error, /isn't coming through/);
    assert.equal(store.get().chat.ready, false);
    const before = reads;
    await store.act.readChat();
    assert.equal(reads, before + 1);
    assert.equal(store.get().chat.error, null);
    doc = { lines: [{ id: "c1", body: "hi" }], ready: true, error: null };
    clock.ms += 2000; client.tick(); await settle();
    assert.equal(store.get().chat.lines.length, 1);
    assert.equal(store.get().chat.error, null);
});

test("the lines stay while the launcher starts over or doesn't answer, and a failing request or tick stops no later read", async () => {
    const { client, store, clock } = open("chat");
    store.openChat(); await settle();
    const lines = store.get().chat.lines;
    const answers = [() => Promise.resolve({ doc: { lines: [], ready: false } }), () => Promise.resolve({ error: "gone" }), () => Promise.reject(new Error("broken")), () => Promise.resolve({ doc: { lines: [{ id: "x" }], ready: true } })];
    client.xhr = () => answers.shift()();
    for (const error of [null, "gone", "broken"]) {
        clock.ms += 2000; client.tick(); await settle();
        assert.deepEqual(store.get().chat.lines, lines);
        assert.equal(store.get().chat.ready, true);
        assert.equal(store.get().chat.error, error);
    }
    client.live = () => { throw new Error("no timing list"); };
    clock.ms += 2000; assert.throws(() => client.tick()); await settle();
    assert.equal(store.get().chat.lines[0].id, "x");
});

test("a request to the launcher always ends, also when it is aborted, never answered or can't be sent", async (t) => {
    t.mock.timers.enable({ apis: ["setTimeout"] });
    let last = null, fail = false;
    class Xhr { open() { last = this; } send() { if (fail) throw new Error("no"); } }
    let addon = null;
    new Function("define", "XMLHttpRequest", main)((_d, make) => { addon = make({}, {}); }, Xhr);
    const ask = () => addon.Client.prototype.xhr.call({ bridge: "http://127.0.0.1:1/x" }, "GET", "/chat");
    let answer = ask(); last.onabort();
    assert.match((await answer).error, /isn't answering/);
    answer = ask(); t.mock.timers.tick(15000);
    assert.match((await answer).error, /isn't answering/);
    fail = true;
    assert.match((await ask()).error, /isn't answering/);
});

test("a tick brings in what main.js sets between documents: results, errors", () => {
    const { client, store } = open("race");
    client.snap = null; client.sessionOn = null; client.live = () => null;
    client.recap = { session: "Race", rows: [], at: 1, dismissed: false };
    client.error = "The launcher isn't answering.";
    client.tick();
    assert.equal(store.get().recap.session, "Race");
    assert.equal(store.get().error, "The launcher isn't answering.");
    store.act.dismissRecap();
    assert.equal(store.get().recap.dismissed, true);
});

test("waits and countdowns", () => {
    const start = open("session-start-host");
    assert.equal(start.store.gateLeft(), 27);
    start.clock.ms += 10000;
    assert.equal(start.store.gateLeft(), 17);
    assert.deepEqual(M.waitingFor(start.store.get()).map((m) => m.name), ["Quinn", "Sky"]);
    assert.equal(M.teamName(open("choosing-teams").store.get(), 7), "Haas");
    assert.equal(M.teamName(open("missing-data").store.get(), 7), "Team 7");
    assert.equal(M.teamName(open("missing-data").store.get(), null), null);
});

test("stop gives the client back its own methods", () => {
    const { client, store } = open("race");
    assert.ok(Object.prototype.hasOwnProperty.call(client, "take"));
    store.stop();
    for (const m of ["take", "topic", "notice", "tick"]) assert.equal(Object.prototype.hasOwnProperty.call(client, m), false, m);
});

test("a full nine-player document costs well under a millisecond", () => {
    const { client, store, room: r } = open("players-9");
    for (let i = 0; i < 12; i++) store.watch((s) => M.members(s).filter((m) => m.ready), () => {});
    const docs = Array.from({ length: 200 }, (_, i) => next(r.doc, (d) => { d.live.members[3].ping_ms = i; }));
    const t = process.hrtime.bigint();
    docs.forEach((d) => client.take(d, true));
    const each = Number(process.hrtime.bigint() - t) / 1e6 / docs.length;
    assert.ok(each < 1, each + " ms");
});

test("the host's answer about the day goes to the room, and nothing else does under that name", async () => {
    const w = open("host-older-day");
    assert.equal((await w.store.act.day({ how: "go_back" })).ok, true);
    assert.equal((await w.store.act.day({ how: "advance" })).ok, false);
    assert.deepEqual(w.sent, [{ method: "go_back", args: {} }]);
});
