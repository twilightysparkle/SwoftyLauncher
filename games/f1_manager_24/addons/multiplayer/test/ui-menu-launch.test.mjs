import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";

const root = path.join(path.dirname(fileURLToPath(import.meta.url)), "../ui/swofty/addons/swofty.f1m-multiplayer");
const settle = () => new Promise((r) => setTimeout(r, 20));

const DOC = { room: { code: "ABCD", slot: "save7", host: false, members: [] }, live: { me: "a", members: [{ id: "a", name: "Robin", host: false, connected: true }], notices: [] } };

// The real main.js and store with the real menu's own rules, at the game's main menu in a room whose career is save7.
async function world({ launch = { action: "none" }, loadGame } = {}) {
    const handle = { remove() {} };
    const listeners = {};
    const posts = [];
    const loads = [];
    const state = { screen: "mainmenu", view: "Frontend" };
    class XMLHttpRequest {
        open(method, url) { this.what = method + " " + url.replace("http://bridge", ""); }
        send(body) {
            if (!this.what.endsWith("/room/trace"))
                posts.push([this.what, body]);
            Promise.resolve().then(() => {
                this.status = 200;
                this.responseText = JSON.stringify(this.what === "GET /room/launch" ? launch : this.what.startsWith("GET") ? DOC : { ok: true });
                this.onload();
            });
        }
    }
    const context = vm.createContext({ XMLHttpRequest, setTimeout: (f, ms) => setTimeout(f, ms > 5000 ? 2000 : 0).unref(), clearTimeout, Promise, WeakMap, console });
    const read = (id) => {
        let out = null;
        context.define = (_d, f) => { out = f; };
        vm.runInContext(fs.readFileSync(path.join(root, id + ".js"), "utf8"), context);
        return out;
    };
    let given = null;
    const Frame = { create: (o) => { given = o; return { sync() {}, covers: () => false, part: () => null }; } };
    const Store = read("mp/store")();
    const on = {};
    const std = {
        h: () => null, preact: { Component: class { } }, options: { bridge: "http://bridge" }, option: (_k, d) => d,
        css: () => handle, every: () => handle,
        events: { on: (n, f) => { (listeners[n] = listeners[n] || []).push(f); return handle; } },
        log: { info() {}, warn() {}, error(l) { throw new Error(l); } },
        screen: { get view() { return state.view; }, get current() { return state.screen; }, is: (id) => id === state.screen },
        native: { available: false, state: "", plugin: () => ({ on: (n, f) => { on[n] = f; }, call: () => Promise.resolve(null) }) },
        ui: { mount: () => handle },
        career: { newCareer: () => Promise.reject(new Error("never here")), loadGame: (slot) => {
            loads.push(slot);
            if (loadGame)
                return loadGame(slot);
            Object.assign(state, { screen: "hub", view: "TeamManagement" });
            listeners.screen.slice().forEach((f) => f({ id: "hub", view: "TeamManagement" }));
            return Promise.resolve();
        } },
    };
    read("main")(read("racecontrol")(), (_ids, ok) => ok(Store), Frame).load(std);
    on.state(DOC);
    const menu = read("mp/menu")({}, {}, {}).model;
    await settle();
    return {
        loads, posts, act: given.act, store: given.store,
        step: () => menu.step(given.store.get(), null, { canOpen: typeof given.act.openCareer === "function" }),
        press: () => given.act.openCareer({ slot: menu.slotOf(given.store.get()) }),
    };
}

test("the menu's tile opens the room's save through the addon's own guarded start", async () => {
    const w = await world();
    assert.equal(w.step().can, true);
    const seen = [];
    w.store.watch((s) => (s && s.launch ? s.launch.state : null), (s) => seen.push(s));
    const pressed = w.press();
    await Promise.resolve();
    assert.equal(w.step().can, false, "a second press can't start it again");
    assert.equal((await w.press()).ok, false);
    assert.deepEqual({ ...(await pressed) }, { ok: true, reason: null });
    assert.deepEqual(w.loads, ["save7"]);
    assert.ok(seen.includes("opening"), "the menu hears of the start at once");
    assert.ok(w.posts.some(([what, body]) => what === "POST /room/loaded" && body.includes("save7")));
});

test("a start the launcher asked for is the menu's too, and is not doubled", async () => {
    let finish = null;
    const w = await world({ launch: { action: "load", slot: "save7" }, loadGame: () => new Promise((ok) => { finish = ok; }) });
    assert.deepEqual(w.loads, ["save7"]);
    assert.equal(w.step().can, false);
    assert.equal((await w.press()).ok, false);
    assert.deepEqual(w.loads, ["save7"]);
    finish();
});

test("a save the game refuses says why in the tile, and can be tried again", async () => {
    const w = await world({ loadGame: () => Promise.reject(new Error("the save is damaged")) });
    const r = await w.press();
    assert.equal(r.ok, false);
    assert.match(r.reason, /damaged/);
    assert.equal(w.step().can, true);
    assert.equal(w.step().label, "Try again");
    await w.press();
    assert.deepEqual(w.loads, ["save7", "save7"]);
});
