// Every room screen that is on, in every room of test/rooms: it mounts, draws and leaves nothing behind.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import "./preview/client.js";

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer");
const main = fs.readFileSync(path.join(root, "main.js"), "utf8");
const settle = async () => { for (let i = 0; i < 12; i++) await new Promise((r) => setImmediate(r)); };

function element() {
    const el = {
        nodeType: 1, childNodes: [], children: [], className: "", textContent: "", isConnected: true, parentNode: null, offsetHeight: 10, offsetWidth: 10,
        scrollTop: 0, scrollHeight: 0, clientHeight: 0,
        style: { setProperty() {}, removeProperty() {}, getPropertyValue: () => "" },
        classList: { add() {}, remove() {}, contains: () => false, toggle() {} },
        appendChild(c) { el.childNodes.push(c); c.parentNode = el; return c; },
        insertBefore(c) { return el.appendChild(c); },
        removeChild(c) { el.childNodes = el.childNodes.filter((x) => x !== c); c.parentNode = null; return c; },
        setAttribute() {}, getAttribute: () => null, removeAttribute() {}, contains: () => false, focus() {}, blur() {},
        addEventListener() {}, removeEventListener() {}, querySelector: () => null, querySelectorAll: () => [],
        getElementsByTagName: () => [], getElementsByClassName: () => [],
        getBoundingClientRect: () => ({ left: 0, top: 0, right: 10, bottom: 10, width: 10, height: 10 }),
    };
    return el;
}

// Draws a tree the way Preact does, without a page: components run, refs get an element.
class Component {
    constructor(props) { this.props = props; this.state = {}; }
    setState(next, done) {
        this.state = Object.assign({}, this.state, typeof next === "function" ? next(this.state, this.props) : next);
        if (done) done();
    }
    forceUpdate() {}
}

function draw(node, live, words) {
    if (Array.isArray(node)) return node.forEach((n) => draw(n, live, words));
    if (typeof node === "string" || typeof node === "number") return void words.push(String(node));
    if (!node || typeof node !== "object") return;
    const { type, props } = node;
    if (typeof type === "function") {
        if (type.prototype && typeof type.prototype.render === "function") {
            const c = new type(props, {});
            c.props = props;
            c.base = element();
            draw(c.render(props, c.state, {}), live, words);
            if (c.componentDidMount) c.componentDidMount();
            draw(c.render(c.props, c.state, {}), live, words);
            live.push(c);
            return;
        }
        return draw(type(props, {}), live, words);
    }
    if (typeof props.ref === "function") props.ref(element());
    draw(props.children, live, words);
}

function world(room) {
    const live = { handles: new Set(), listeners: new Set(), timers: new Set() };
    const target = () => ({
        addEventListener: (n, f, c) => live.listeners.add(n + (c ? "!" : "")),
        removeEventListener: (n, f, c) => live.listeners.delete(n + (c ? "!" : "")),
    });
    const body = element();
    globalThis.document = Object.assign(target(), { body, head: element(), documentElement: element(), activeElement: null, hidden: false,
        createElement: element, createTextNode: (t) => ({ nodeType: 3, nodeValue: t }), getElementById: () => null,
        querySelector: () => null, querySelectorAll: () => [], getElementsByTagName: () => [], getElementsByClassName: () => [] });
    globalThis.window = Object.assign(target(), { innerHeight: 1080, innerWidth: 1920 });
    globalThis.getComputedStyle = () => ({ position: "relative", getPropertyValue: () => "" });
    globalThis.requestAnimationFrame = (f) => setTimeout(f, 1);
    globalThis.cancelAnimationFrame = clearTimeout;
    const handle = (kind, extra) => {
        const h = Object.assign({ kind, update() {}, redraw() {}, remove() { live.handles.delete(h); } }, extra);
        live.handles.add(h);
        return h;
    };
    const h = (type, props, ...kids) => ({ type, props: Object.assign({}, type && type.defaultProps, props, { children: kids.flat(9) }) });
    const race = room.race || { session: { inWeekend: false, inSession: false, state: "none", kind: null }, cars: [] };
    const std = {
        version: "1.2.0", h, preact: { Component, h }, log: { info() {}, warn() {}, error() {} }, url: (p) => p, css: (p) => handle("css " + p),
        option: (_k, d) => d, race: Object.assign({ standings: [], player: null }, race), career: {}, flow: { onContinue: () => handle("continue") }, gate: {},
        events: { on: (n, fn) => handle("on " + n, { fn }), once: (n, fn) => handle("once " + n, { fn }) },
        every: (ms, fn) => handle("every", { fn }), after: (ms, fn) => handle("after", { fn }),
        ui: { mount: (area, C, props) => handle("mount " + area, { C, props: Object.assign({ std, tick: 0 }, props) }), areas: [] },
        screen: { current: room.screen, view: room.view, weekend: room.view === "RaceWeekend", covered: false, is: (id) => id === room.screen },
        menu: { open() {}, close() {}, isOpen: false },
        game: { require: () => Promise.resolve(null), peek: () => null, modules: () => ({}), hide: () => handle("hide"), cssText: () => handle("text"),
            engine: { on: () => handle("engine"), send() {} }, data: { get: () => undefined, getMany: () => ({}), children: () => [], watch: () => handle("watch"), watchChildren: () => handle("children") } },
    };
    return { std, live };
}

function files() {
    const cache = {};
    return function load(id) {
        const name = id.replace(/^\.\//, "");
        if (cache[name]) return cache[name];
        let out = null;
        const define = (deps, make) => {
            out = make(...deps.map((d) => {
                const to = path.posix.normalize(path.posix.join(path.posix.dirname(name), d));
                return load(to);
            }));
        };
        new Function("define", fs.readFileSync(path.join(root, name + ".js"), "utf8"))(define);
        cache[name] = out;
        return out;
    };
}

const Frame = files()("mp/index");
const rooms = fs.readdirSync(path.join(here, "rooms")).filter((f) => f.endsWith(".json"));

test("there are rooms and screens to try", () => {
    assert.ok(rooms.length > 40);
    assert.ok(Frame.MODULES.some((m) => m.on !== false));
});

for (const entry of Frame.MODULES.filter((m) => m.on !== false)) {
    test(`mp/${entry.id} in every room: it draws, never fails and removes itself`, async () => {
        for (const file of rooms) {
            const room = JSON.parse(fs.readFileSync(path.join(here, "rooms", file), "utf8"));
            const { std, live } = world(room);
            const load = files();
            const { client } = globalThis.RoomPreview.open(main, room, std);
            std.native.call = () => Promise.resolve({ status: "unavailable", reason: "no game", result: null });
            std.native.on = (n, fn) => { const h = { kind: "native " + n, fn, remove() { live.handles.delete(h); } }; live.handles.add(h); return h; };
            await settle();
            const logs = [];
            const store = load("mp/store").create(client, { log: (l) => logs.push(l) });
            const before = live.handles.size;
            const frame = load("mp/index").create({ std, store, act: store.act, modules: [entry], log: (l) => logs.push(l),
                load: (id, ok, bad) => { let m; try { m = load("mp/" + id.slice(5)); } catch (e) { return bad(e); } ok(m); } });
            frame.sync(true);
            await settle();
            const drawn = [];
            for (const h of [...live.handles].filter((x) => x.C)) draw({ type: h.C, props: h.props }, drawn, []);
            await settle();
            for (const h of [...live.handles].filter((x) => x.fn && (x.kind === "every" || x.kind === "on screen"))) h.fn({ id: room.screen, view: room.view });
            for (const h of [...live.handles].filter((x) => x.C)) draw({ type: h.C, props: h.props }, drawn, []);
            await settle();
            assert.deepEqual(logs, [], file);
            assert.equal(frame.states()[entry.id], "in", file);
            drawn.forEach((c) => { if (c.componentWillUnmount) c.componentWillUnmount(); });
            frame.sync(false);
            await settle();
            // A module that outlives the room only goes with the whole page.
            assert.equal(frame.states()[entry.id], entry.when === "stays" ? "in" : "out", file);
            frame.stop();
            await settle();
            assert.equal(live.handles.size, before, `${file}: left ${[...live.handles].map((h) => h.kind)}`);
            assert.deepEqual([...live.listeners], [], file);
            store.stop();
        }
    });
}
