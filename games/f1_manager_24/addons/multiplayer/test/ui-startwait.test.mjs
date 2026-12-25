// The host's race before its lights: who it waits for, how long, and the ways to start it without them.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";
import { createStage } from "./ui-rules-stage.mjs";
import { Words } from "./words-module.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const mp = path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer/mp");
const ROOM = fs.readFileSync(path.join(here, "rooms/race-host.json"), "utf8");
const G = { keyCode: 71 };
const plain = (label) => String(label).replace(/^\[STRING_LITERAL:Value=\|(.*)\|\]$/, "$1");

function room(ids, change) {
    const doc = JSON.parse(ROOM);
    const race = doc.doc.live.race;
    race.pause = { on: false, by: "", who: "", at: 1, why: "" };
    race.loading = ids;
    race.lights = ids && { waiting_for: ids, wait_until_ms: doc.now * 1000 + 45_000 };
    if (change)
        change(doc.doc.live);
    return doc;
}

async function world(ids, { change, answer = { ok: true }, lets = true } = {}) {
    const stage = createStage({ room: room(ids, change) });
    const made = {};
    const load = (n) => {
        if (n in made)
            return made[n];
        let out = null;
        stage.context.define = (deps, f) => { out = f(...deps.map((d) => load(d.replace("./", "")))); };
        vm.runInContext(fs.readFileSync(path.join(mp, n + ".js"), "utf8"), stage.context, { filename: n });
        return (made[n] = out);
    };
    stage.useStore(load("store"));
    const h = stage.std.h;
    class Button extends stage.preact.Component { render(p) { return h("div", { className: "test-button", onClick: p.disabled ? undefined : p.onSelect }, plain(p.label)); } }
    class Info extends stage.preact.Component { render(p) { return h("div", { className: "test-info" }, h("div", { className: "test-title" }, plain(p.title)), h("div", { className: "test-text" }, p.description), p.children); } }
    const parts = { "common/components/SimpleButton": { SimpleButton: Button }, "project/components/SimpleButton": { SimpleButton: Button } };
    const game = Object.assign({}, stage.std.game, { require: (id) => (parts[id] ? Promise.resolve(parts[id]) : /InfoPanel$/.test(id) ? Promise.resolve({ InfoPanel: Info }) : stage.std.game.require(id)) });
    const sent = [];
    const act = Object.assign({}, stage.act, { advance: (a) => { sent.push(JSON.parse(JSON.stringify(a))); return Promise.resolve(answer); } });
    const before = stage.left();
    const presses = [];
    load("pause").endPause = () => { presses.push(1); return lets; };
    const undo = load("startwait").mount(Object.create(stage.std, { game: { value: game } }), stage.store, act);
    await stage.run(300);
    const find = (cls) => stage.document.querySelector("." + cls);
    const words = (cls) => { const el = find(cls); return el ? el.textContent : ""; };
    return {
        stage, sent, presses, undo, before, module: load("startwait"),
        says: () => [words("test-title"), words("test-text"), words("test-button")],
        click: async () => { find("test-button").click(); await stage.run(50); },
        key: async (e) => { stage.context.dispatchEvent(Object.assign({ type: "keydown" }, G, e)); await stage.run(50); },
        set: async (next, more) => { stage.set(room(next, more)); await stage.run(300); },
    };
}

test("the host reads who the race waits for and how long, and starts it with a click", async () => {
    const w = await world(["u-ash"]);
    assert.deepEqual(w.says(), ["Waiting for Ash to load", "The race starts in 45 s at the latest. Press G to start it now. Ash joins when their game has loaded.", "Start without Ash"]);
    assert.equal(w.module.isUp(), true);
    await w.stage.run(10_000);
    assert.match(w.says()[1], /in 35 s at the latest/);
    await w.click();
    assert.deepEqual(w.sent, [{ without: ["u-ash"] }]);
    await w.set(null);
    assert.deepEqual([w.says(), w.module.isUp()], [["", "", ""], false], "the race goes on");
    w.undo();
    await w.stage.run(1000);
    assert.deepEqual(w.stage.left(), w.before);
    assert.deepEqual(w.stage.errors, []);
});

test("with several players loading it names two, and the button starts the race without all of them", async () => {
    const w = await world(["u-ash", "u-quinn"]);
    assert.deepEqual([w.says()[0], w.says()[2]], ["Waiting for Ash and Quinn to load", "Start without 2 players"]);
    await w.set(["u-ash", "u-quinn", "u-sky", "u-rowan"]);
    assert.deepEqual([w.says()[0], w.says()[2]], ["Waiting for Ash, Quinn and 2 more to load", "Start without 4 players"]);
    assert.match(w.says()[1], / They join when their games have loaded\.$/);
    await w.key();
    assert.deepEqual(w.sent, [{ without: ["u-ash", "u-quinn", "u-sky", "u-rowan"] }]);
    await w.set(["u-rowan"]);
    assert.deepEqual([w.says()[0], w.says()[2]], ["Waiting for Rowan to load", "Start without Rowan"]);
    w.undo();
});

test("the shared race line finds the panel while it is up, and no longer after the button or once the wait has run out", async () => {
    const place = /var WAIT = "\.([\w-]+)";/.exec(fs.readFileSync(path.join(mp, "live.js"), "utf8"))[1];
    for (const ends of ["button", "time"]) {
        const w = await world(["u-ash"]);
        const up = () => !!w.stage.document.querySelector("." + place);
        assert.equal(up(), true, ends);
        if (ends === "button")
            await w.click();
        else
            await w.stage.run(46_000);
        await w.set(null);
        assert.equal(up(), false, ends);
        w.undo();
    }
});

test("the time left is said only while there is some", async () => {
    const w = await world(["u-ash"]);
    await w.stage.run(46_000);
    assert.equal(w.says()[1], "The race starts now. Ash joins when their game has loaded.");
    await w.set(["u-ash"], (l) => { delete l.race.lights.wait_until_ms; });
    assert.equal(w.says()[1], "Press G to start it now. Ash joins when their game has loaded.");
    w.undo();
});

test("the words for a career that loads and for a race that loads are two", () => {
    assert.equal(typeof Words.loading({ name: "Hana" }), "string");
    const live = { me: "a", members: [{ id: "a", name: "Hana" }, { id: "b", name: "Bo" }], race: { loading: ["b"] } };
    assert.deepEqual({ ...Words.stillLoading(live), ids: [...Words.stillLoading(live).ids] }, { ids: ["b"], names: "Bo", text: "Waiting for Bo to load" });
});

test("only G starts the race, once, and only while it waits", async () => {
    const w = await world(["u-ash"]);
    for (const e of [{ keyCode: 32 }, { keyCode: 84 }, { repeat: true }, { ctrlKey: true }, { altKey: true }, { metaKey: true }])
        await w.key(e);
    const field = w.stage.document.createElement("input");
    w.stage.document.activeElement = field;
    await w.key();
    assert.deepEqual(w.sent, []);
    w.stage.document.activeElement = w.stage.document.body;
    await w.key();
    assert.equal(w.sent.length, 1);
    await w.set(null);
    await w.key();
    assert.equal(w.sent.length, 1, "nothing waits");
    await w.set(["u-ash"]);
    w.undo();
    await w.key();
    assert.equal(w.sent.length, 1, "it is gone");
});

test("nobody else gets the panel, and a paused room starts no race", async () => {
    const cases = {
        "a guest": (l) => { l.me = "u-ash"; },
        "a paused room": (l) => { l.race.pause.on = true; },
        "nobody left to wait for": (l) => { l.race.loading = l.race.lights.waiting_for = []; },
        "a race that doesn't wait": (l) => { l.race.lights = null; },
    };
    for (const [what, change] of Object.entries(cases)) {
        const w = await world(["u-quinn"], { change });
        await w.key();
        assert.deepEqual([w.says(), w.sent], [["", "", ""], []], what);
        w.undo();
    }
});

test("a refused start is said for a while, and can be tried again", async () => {
    const w = await world(["u-ash"], { answer: { ok: false, reason: "Not now." } });
    await w.click();
    assert.equal(w.says()[1], "Not now.");
    await w.click();
    assert.equal(w.sent.length, 2);
    await w.stage.run(9000);
    assert.match(w.says()[1], /at the latest/);
    w.undo();
});

test("a race that stands on with nobody left to wait for can still be started, by a click or the key", async () => {
    const stands = (l) => { l.race.still_paused = true; };
    for (const lets of [true, false]) {
        const w = await world(null, { change: stands, lets });
        await w.key();
        assert.deepEqual([w.says(), w.presses.length], [["", "", ""], 0], "the page does it by itself first");
        await w.stage.run(2500);
        assert.deepEqual(w.says(), ["The race is still paused", "Press G to start it now.", "Start the race"]);
        await w.click();
        await w.key();
        assert.deepEqual([w.presses.length, w.sent], [2, []]);
        assert.equal(w.says()[1], lets ? "Press G to start it now." : "The game didn't take it. Try again.");
        await w.set(null);
        assert.deepEqual(w.says(), ["", "", ""], "it runs");
        w.undo();
        await w.stage.run(1000);
        assert.deepEqual(w.stage.left(), w.before);
    }
    const paused = await world(null, { change: (l) => { stands(l); l.race.pause.on = true; } });
    await paused.stage.run(2500);
    assert.deepEqual(paused.says(), ["", "", ""]);
    paused.undo();
});

test("a refused start is no longer said once the race stands on for nobody", async () => {
    const w = await world(["u-ash"], { answer: { ok: false, reason: "Not now." } });
    await w.click();
    assert.equal(w.says()[1], "Not now.");
    await w.set(null, (l) => { l.race.still_paused = true; });
    await w.stage.run(2500);
    assert.deepEqual(w.says(), ["The race is still paused", "Press G to start it now.", "Start the race"]);
    w.undo();
});
