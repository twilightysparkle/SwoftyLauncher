"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

const CORE = path.join(__dirname, "..", "core");

function define(file, lookup) {
    let deps = null;
    let factory = null;
    new Function("define", "console", "setTimeout", "clearTimeout", fs.readFileSync(path.join(CORE, file), "utf8"))(
        (d, f) => { deps = d; factory = f; }, { log() { }, warn() { }, error() { } }, () => 0, () => { });
    const exports = {};
    factory.apply(null, deps.map((d) => (d === "exports" ? exports : d === "require" ? () => ({}) : lookup[d])));
    return exports;
}

const settle = () => new Promise((resolve) => setImmediate(resolve));

function load(answer) {
    const sent = [];
    const log = define("lib/log.js", { "./http": {} });
    const connect = () => {
        const socket = {
            bufferedAmount: 0,
            send(text) {
                const m = JSON.parse(text);
                sent.push(m);
                const reply = (answer && answer(m)) || { status: "ok", result: null };
                queueMicrotask(() => socket.onmessage({ data: JSON.stringify(Object.assign({ id: m.id }, reply)) }));
            },
            close() { },
        };
        return Promise.resolve({ port: 47830, socket, hello: { capabilities: {} } });
    };
    const native = define("std/native.js", {
        "../lib/native": { connect, hello: () => Promise.resolve(null) },
        "../lib/log": log,
        "../lib/trigger": { watch: () => ({ remove() { } }), hooked: () => true },
    });
    native.setOpen(true);
    log.setMirror(native.log);
    native.onConnection(log.drain);
    const lines = () => sent.filter((m) => m.method === "log").map((m) => m.args);
    return { log, lines, sent, open: () => native.forAddon("you.mod").ready };
}

test("info, warn and error lines written before the connection reach the native core once it opens", async () => {
    const w = load();
    w.log.core.info("starting");
    w.log.scoped("you.mod").warn("careful");
    w.log.core.debug("not this");
    assert.deepEqual(w.lines(), []);
    await w.open();
    await settle();
    w.log.core.error("x".repeat(5000));
    await settle();
    const lines = w.lines();
    assert.deepEqual(lines.slice(0, 2), [{ level: "info", source: "core", text: "starting" }, { level: "warn", source: "you.mod", text: "careful" }]);
    assert.deepEqual([lines.length, lines[2].level, lines[2].text.length], [3, "error", 1000]);
    assert.equal(w.sent.find((m) => m.method === "log").addon, "swofty.core");
});

test("only the newest hundred lines wait for a connection", async () => {
    const w = load();
    for (let i = 0; i < 150; ++i)
        w.log.core.info("line " + i);
    await w.open();
    for (let i = 0; i < 20; ++i)
        await settle();
    assert.equal(w.lines().length, 100);
    assert.equal(w.lines()[0].text, "line 50");
});

test("a chatty addon can't grow the queue, and the core's lines still get through", async () => {
    const w = load();
    await w.open();
    for (let i = 0; i < 5000; ++i)
        w.log.scoped("you.mod").info("spam " + i);
    w.log.core.info("mine");
    for (let i = 0; i < 20; ++i)
        await settle();
    const texts = w.lines().map((l) => l.text);
    assert.ok(texts.length >= 80 && texts.length <= 85, String(texts.length));
    assert.match(texts.at(-2), /^suppressed \d+ lines that came too fast$/);
    assert.equal(texts.at(-1), "mine");
});

test("a native core without the call is asked once, and nothing is said about it", async () => {
    const w = load((m) => m.method === "log" ? { status: "refused", reason: "unknown core method log" } : null);
    await w.open();
    w.log.core.info("one");
    await settle();
    const before = w.log.lines().length;
    w.log.core.info("two");
    await settle();
    assert.equal(w.lines().length, 1);
    assert.equal(w.log.lines().length, before + 1);
});
