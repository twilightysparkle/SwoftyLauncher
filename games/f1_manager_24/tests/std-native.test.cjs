"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

const CORE = path.join(__dirname, "..", "core");

function define(file, lookup) {
    let deps = null;
    let factory = null;
    new Function("define", "setTimeout", "clearTimeout", fs.readFileSync(path.join(CORE, file), "utf8"))(
        (d, f) => { deps = d; factory = f; }, () => 0, () => { });
    const exports = {};
    factory.apply(null, deps.map((d) => (d === "exports" ? exports : d === "require" ? () => ({}) : lookup[d])));
    return exports;
}

const settle = () => new Promise((resolve) => setImmediate(resolve));

function load(answer, closed) {
    const warned = [];
    const sent = [];
    const opened = [];
    let socket = null;
    let watcher = null;
    const connect = () => {
        socket = {
            bufferedAmount: 0,
            send(text) {
                const m = JSON.parse(text);
                sent.push(m);
                const reply = (answer && answer(m)) || { status: "ok", result: null };
                queueMicrotask(() => socket.onmessage({ data: JSON.stringify(Object.assign({ id: m.id }, reply)) }));
            },
            close() { },
        };
        opened.push(socket);
        return Promise.resolve({ port: 47830, socket, hello: { capabilities: { "race.read": "ok", "career.flow": "ok" } } });
    };
    const log = { core: { info() { }, warn(text) { warned.push(text); }, error() { } }, scoped: () => log.core };
    const trigger = { watch(fn) { watcher = fn; return { remove() { } }; }, hooked: () => true };
    const native = define("std/native.js", {
        "../lib/native": { connect, hello: () => Promise.resolve(null) },
        "../lib/log": log,
        "../lib/trigger": trigger,
    });
    native.setOpen(!closed);
    const wrappers = define("std/wrappers.js", { "./tracks": {}, "./gate": { drop() { } } });
    const drop = () => socket.onclose();
    return { native, wrappers, sent, opened, warned, drop, push: (event, data) => socket.onmessage({ data: JSON.stringify({ event, data }) }), order: (...args) => watcher(args) };
}

test("an addon that lists nothing reads what the native side can do and calls any of it", async () => {
    const w = load();
    const std = w.native.forAddon("you.mod");
    assert.equal(w.opened.length, 0);
    assert.equal(std.available, false);
    assert.match(std.status("race.read"), /^unavailable: /);
    assert.equal(w.opened.length, 0, "reading the state opens nothing");
    assert.equal(await std.ready, true);
    assert.equal(std.capabilities["race.read"], "ok");
    assert.equal(std.status("career.flow"), "ok");
    assert.equal((await std.call("race.read", "frame", null)).status, "ok");
    assert.deepEqual(w.sent.map((m) => [m.addon, m.capability, m.method]), [["you.mod", "race.read", "frame"]]);
});

for (const [name, use] of [
    ["ready", (std) => std.ready],
    ["call", (std) => std.call("game", "state", null)],
    ["on", (std) => std.on("state_changed", () => { })],
    ["a connection listener", (std) => std.on("connection", () => { })],
    ["release", (std) => std.release("career.flow")],
]) {
    test("the one socket opens at the first use, by " + name, async () => {
        const w = load();
        let heard = 0;
        w.native.onFirstUse(() => { heard += 1; });
        const a = w.native.forAddon("a.one");
        const b = w.native.forAddon("b.two");
        assert.equal(w.opened.length, 0);
        use(a);
        use(b);
        await b.ready;
        assert.equal(w.opened.length, 1);
        assert.equal(heard, 1);
        w.native.onFirstUse(() => { heard += 1; });
        assert.equal(heard, 2);
    });
}

test("a typed wrapper is a use, and building it is not", async () => {
    const w = load();
    const flow = w.wrappers.flow(w.native.forAddon("you.mod"));
    assert.equal(w.opened.length, 0);
    await flow.hold("a question");
    assert.equal(w.opened.length, 1);
    assert.deepEqual(w.sent[0].args, { reason: "a question" });
});

test("another addon's claim reaches the caller as it is, and release gives one back", async () => {
    const w = load((m) => (m.method === "hold" ? { status: "busy", reason: "in use by a.one" } : null));
    const std = w.native.forAddon("b.two");
    const reply = await std.call("career.flow", "hold", { reason: "x" });
    assert.deepEqual(reply, { status: "busy", reason: "in use by a.one", result: null });
    await assert.rejects(w.wrappers.flow(std).hold("x"), { status: "busy", reason: "in use by a.one" });
    assert.equal((await std.release("career.flow")).status, "ok");
    const last = w.sent.pop();
    assert.deepEqual([last.addon, last.capability, last.method, last.args], ["b.two", "", "release", { capability: "career.flow" }]);
    assert.equal((await std.release()).status, "refused");
});

test("an addon calls its own DLL and hears its events", async () => {
    const w = load((m) => ({ status: "ok", result: { pong: m.args.n } }));
    const std = w.native.forAddon("you.mod");
    assert.deepEqual((await std.call("plugin:you.mod", "ping", { n: 1 })).result, { pong: 1 });
    assert.deepEqual((await std.plugin("you.mod").call("ping", { n: 2 })).result, { pong: 2 });
    assert.deepEqual(w.sent.map((m) => [m.capability, m.method]), [["plugin:you.mod", "ping"], ["plugin:you.mod", "ping"]]);
    const got = [];
    std.plugin("you.mod").on("lap", (data) => got.push(data));
    w.push("you.mod.lap", { lap: 3 });
    assert.deepEqual(got, [{ lap: 3 }]);
});

test("race orders are reported on behalf of the first addon that uses race.control", async () => {
    const w = load();
    const reader = w.native.forAddon("a.reader");
    await reader.call("race.read", "frame", null);
    await w.native.forAddon("b.control").call("race.control", "set_controllers", {});
    w.sent.length = 0;
    w.order("DriverCommandPaceChange", 3, 2);
    assert.deepEqual(w.sent.map((m) => [m.addon, m.capability, m.method]), [["b.control", "", "local_command"]]);
});

const listened = (w) => w.sent.filter((m) => m.method === "listen").map((m) => [m.addon, m.capability, m.args.event]);

test("the core hears once a connection which events addons listen for, before their calls", async () => {
    const w = load();
    const a = w.native.forAddon("a.one");
    const b = w.native.forAddon("b.two");
    w.native.listen("career.page_ask", () => { });
    a.on("day_advanced", () => { });
    b.on("day_advanced", () => { });
    b.on("connection", () => { });
    await a.call("game", "state", null);
    assert.deepEqual(w.sent.map((m) => m.method), ["listen", "state"]);
    w.wrappers.flow(b).onContinue(() => { });
    b.on("you.mod.lap", () => { });
    await settle();
    const all = [["a.one", "", "day_advanced"], ["b.two", "", "continue_pressed"], ["b.two", "", "you.mod.lap"]];
    assert.deepEqual(listened(w), all);
    w.sent.length = 0;
    w.drop();
    await a.ready;
    await settle();
    assert.deepEqual(listened(w).sort(), all.sort());
});

test("an event that can't fire is said, and a core without listen is left alone", async () => {
    for (const [reply, said] of [
        [{ status: "unavailable", reason: "build" }, 1],
        [{ status: "refused", reason: "unknown core method listen" }, 0],
        [{ status: "ok" }, 0],
    ]) {
        const w = load(() => reply);
        w.native.forAddon("you.mod").on("race.tick", () => { });
        await settle();
        await settle();
        assert.equal(listened(w).length, 1);
        assert.equal(w.warned.length, said, reply.status);
    }
});

test("the core's own listeners open nothing and send no listen", () => {
    const w = load();
    w.native.listen("career.page_ask", () => { });
    w.native.onConnection(() => { });
    w.native.tell("screen", { id: "hub" });
    assert.equal(w.opened.length, 0);
});

test("with the API off an addon reaches only what its manifest lists", async () => {
    const w = load(null, true);
    const none = w.native.forAddon("a.none", []);
    assert.equal(await none.ready, false);
    assert.equal((await none.call("race.read", "frame", null)).status, "refused");
    none.on("race.tick", () => { });
    assert.equal(w.opened.length, 0);
    const reader = w.native.forAddon("b.reader", ["race.read"]);
    assert.equal((await reader.call("race.read", "frame", null)).status, "ok");
    assert.equal((await reader.call("career.flow", "hold", {})).status, "refused");
    assert.match(reader.status("career.flow"), /did not list career.flow/);
    reader.on("state_changed", () => { });
    await settle();
    assert.deepEqual(w.sent.map((m) => m.method), ["frame"]);
    assert.deepEqual(reader.permissions, ["race.read"]);
});
