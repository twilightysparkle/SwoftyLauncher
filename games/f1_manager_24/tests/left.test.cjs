"use strict";
const test = require("node:test");
const assert = require("node:assert");
const fs = require("node:fs");
const path = require("node:path");

const CORE = path.join(__dirname, "..", "core");

function define(file, lookup) {
    let deps = null;
    let factory = null;
    new Function("define", fs.readFileSync(path.join(CORE, file), "utf8"))((d, f) => { deps = d; factory = f; });
    const exports = {};
    factory.apply(null, deps.map((d) => (d === "exports" ? exports : d === "require" ? () => ({}) : lookup[d])));
    return exports;
}

function load() {
    const log = { core: { info() {}, warn() {}, error() {}, debug() {} }, scoped: () => log.core };
    let sockets = 0;
    let socket = null;
    const probe = { connect: () => { sockets++; socket = { send() {}, close() {}, bufferedAmount: 0 }; return Promise.resolve({ socket, port: 1, hello: {} }); }, hello: () => Promise.resolve(null) };
    const native = define("std/native.js", { "../lib/native": probe, "../lib/log": log, "../lib/trigger": { watch: () => ({}), hooked: () => false } });
    let modules = null;
    const loaded = new Promise((resolve) => { modules = resolve; });
    const left = define("std/left.js", { "../lib/log": log, "../lib/game": { loadAll: () => loaded } });
    const drawn = [];
    const preact = { h: (type, props) => ({ type, props }), render: (node) => { drawn.push(node); } };
    global.document = { createElement: () => ({}), body: { appendChild() {} } };
    const installed = left.install({ modules: { preact }, native });
    const ready = () => {
        modules({
            "project/modules/dialogsModule/components/HorizontalDialogBox": { ModalHorizontalDialogBox: "dialog", DefaultDialogButtons: { Confirm: 1 } },
            "project/modules/dialogsModule/data/DialogTypes": { EDialogStatus: { DialogNegative: 1 } },
            "project/utils/VoltaLayerPriority": { VoltaLayerPriority: { ImportantDialogBox: 1 } },
            "project/utils/VoltaModuleFocusPriority": { VoltaModuleFocusPriority: { ConfirmLoadSaveDialog: 1 } },
        });
        return installed;
    };
    return {
        left, native, drawn, ready,
        sockets: () => sockets,
        feed: (data) => socket.onmessage({ data: JSON.stringify({ event: "race.puppet_feed", data }) }),
        dialog: () => drawn[drawn.length - 1],
    };
}

test("the player is told once that the room is gone, and can close it", async () => {
    const t = load();
    await t.ready();
    await t.native.start({ keep: true });
    t.feed({ state: "showing", left: false });
    assert.ok(!t.dialog());
    t.feed({ state: "holding", left: true });
    assert.strictEqual(t.dialog().props.title, t.left.TITLE);
    assert.strictEqual(t.dialog().props.richDescription, t.left.MESSAGE);
    t.dialog().props.onDefaultOK();
    assert.strictEqual(t.dialog(), null);
    t.feed({ state: "holding", left: true });
    assert.strictEqual(t.dialog(), null);
});

test("a room that comes back closes it, and leaving again says it again", async () => {
    const t = load();
    await t.ready();
    await t.native.start({ keep: true });
    t.feed({ left: true });
    t.feed({ left: false });
    assert.strictEqual(t.dialog(), null);
    t.feed({ left: true });
    assert.strictEqual(t.dialog().props.title, t.left.TITLE);
});

test("one that comes before the game's dialog has loaded is shown once it has", async () => {
    const t = load();
    await t.native.start({ keep: true });
    t.feed({ left: true });
    assert.strictEqual(t.drawn.length, 0);
    await t.ready();
    assert.strictEqual(t.dialog().props.title, t.left.TITLE);
});

test("outside a room it opens no connection and draws nothing", async () => {
    const t = load();
    await t.ready();
    assert.strictEqual(t.sockets(), 0);
    assert.ok(!t.dialog());
});
