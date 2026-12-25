import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer");

function frameModule() {
    let out = null;
    vm.runInNewContext(fs.readFileSync(path.join(root, "mp/index.js"), "utf8"), { define: (_d, f) => { out = f(); }, setTimeout, WeakMap });
    return out;
}

const Frame = frameModule();

function fakeStd() {
    const live = new Set();
    const handle = (kind, extra) => {
        const h = Object.assign({ kind, remove() { live.delete(h); } }, extra);
        live.add(h);
        return h;
    };
    const std = Object.freeze({
        live,
        h: (type, props, ...kids) => ({ type, props, kids }),
        css: (p) => handle("css " + p),
        every: (ms, fn) => handle("every", { fn }),
        after: (ms, fn) => handle("after", { fn }),
        events: Object.freeze({ on: (n, fn) => handle("on " + n, { fn }), once: (n, fn) => handle("once " + n, { fn }) }),
        ui: Object.freeze({ mount: (area, C) => handle("mount " + area, { C }) }),
        flow: Object.freeze({ onContinue: (fn) => handle("continue", { fn }) }),
        game: Object.freeze({
            require: () => Promise.resolve({}),
            hide: (s) => handle("hide " + s),
            cssText: () => handle("cssText"),
            engine: Object.freeze({ on: (n, fn) => handle("engine " + n, { fn }), send() {} }),
            data: Object.freeze({ get: () => 7, watch: (c, p, fn) => handle("watch", { fn }), watchChildren: (c, fn) => handle("children", { fn }) }),
        }),
    });
    return std;
}

function rig(mods, table) {
    const std = fakeStd();
    const logs = [];
    const later = [];
    let off = "";
    const frame = Frame.create({
        std, store: { s: 1 }, act: { a: 1 }, shared: [],
        modules: table || Object.keys(mods).map((id) => ({ id })),
        places: Object.fromEntries(Object.keys(mods).map((id) => ["place-" + id, [id]])),
        load: (id, ok, bad) => { const m = mods[id.slice(5)]; if (m instanceof Error) bad(m); else ok(m); },
        log: (l) => logs.push(l), defer: (fn) => later.push(fn), off: () => off,
    });
    return { std, logs, frame, flush: () => later.splice(0).forEach((f) => f()), off: (t) => { off = t; frame.sync(); } };
}

const kinds = (std) => [...std.live].map((h) => h.kind).sort();

test("a module comes with the room, gets its css and store, and leaves nothing behind", () => {
    let got = null;
    let undone = 0;
    const r = rig({ day: { mount(std, store, act) {
        got = [store.s, act.a];
        std.ui.mount("hub.top", () => null);
        std.every(500, () => {});
        std.after(10, () => {});
        std.events.on("screen", () => {});
        std.flow.onContinue(() => {});
        std.game.hide(".x");
        std.game.cssText("y");
        std.game.engine.on("Z", () => {});
        std.game.data.watch("c", "p", () => {});
        assert.equal(std.game.data.get(), 7);
        return () => { undone += 1; };
    } } });
    r.frame.sync(false);
    assert.deepEqual(kinds(r.std), []);
    assert.equal(r.frame.covers("place-day"), false);
    r.frame.sync(true);
    assert.deepEqual(got, [1, 1]);
    assert.equal(r.std.live.size, 10);
    assert.ok(kinds(r.std).includes("css mp/day.css"));
    assert.equal(r.frame.covers("place-day"), true);
    r.frame.sync(true);
    assert.equal(r.std.live.size, 10, "a second look at the same room mounts nothing twice");
    r.frame.sync(false);
    assert.equal(undone, 1);
    assert.deepEqual(kinds(r.std), []);
    assert.equal(r.frame.covers("place-day"), false);
    r.frame.sync(true);
    assert.equal(r.std.live.size, 10, "the next room brings it back");
});

test("an error in one module is logged once, switches only that one off and gives its place back", () => {
    const bad = { mount(std) { std.ui.mount("hub.top", function Broken() { throw new Error("boom"); }); return () => {}; } };
    const good = { mount(std) { std.ui.mount("hub.top", () => "ok"); return () => {}; } };
    const r = rig({ bad, good });
    r.frame.sync(true);
    const broken = [...r.std.live].find((h) => h.C && h.C.name !== undefined && (() => { try { return h.C() === null; } catch { return false; } })());
    assert.equal(broken.C(), null);
    assert.equal(r.frame.covers("place-bad"), false);
    assert.equal(r.frame.covers("place-good"), true);
    r.flush();
    assert.equal(r.logs.length, 1);
    assert.match(r.logs[0], /^mp\/bad is off, Broken failed: .*boom/);
    assert.deepEqual(kinds(r.std), ["css mp/good.css", "mount hub.top"]);
    r.frame.sync(true);
    assert.equal(r.frame.states().bad, "failed");
});

test("a mount, a load, a listener, a timer and a component's lifecycle that throw are caught the same way", () => {
    class Late { render() { return null; } componentDidMount() { throw new Error("late"); } }
    const cases = {
        mount: { mount(std) { std.every(1, () => {}); throw new Error("no"); } },
        load: new Error("not found"),
        shape: {},
        undo: { mount() {} },
        listener: { mount(std) { std.events.on("e", () => { throw new Error("x"); }); return () => {}; } },
        timer: { mount(std) { std.every(9, () => { throw new Error("x"); }); return () => {}; } },
        life: { mount(std) { std.ui.mount("hub", Late); return () => {}; } },
    };
    for (const [id, mod] of Object.entries(cases)) {
        const r = rig({ [id]: mod });
        r.frame.sync(true);
        [...r.std.live].forEach((h) => { if (h.fn) { h.fn(); h.fn(); } if (h.C) new h.C().componentDidMount(); });
        r.flush();
        assert.equal(r.frame.states()[id], "failed", id);
        assert.equal(r.logs.length, 1, id);
        assert.deepEqual(kinds(r.std), [], id);
    }
});

test("a store watcher that throws switches its module off, and none stays behind", () => {
    const watchers = new Set();
    const store = { get: () => ({}), watch: (sel, fn) => { const w = { sel, fn }; watchers.add(w); return () => watchers.delete(w); } };
    const logs = [];
    const frame = Frame.create({
        std: fakeStd(), store, shared: [], modules: [{ id: "a", css: false }, { id: "b", css: false }], defer: (f) => f(), log: (l) => logs.push(l),
        load: (id, ok) => ok({ mount(_std, s) {
            s.watch("race", () => { if (id === "./mp/a") throw new Error("x"); });
            s.watch("day", () => {})();
            return () => {};
        } }),
    });
    frame.sync(true);
    assert.equal(watchers.size, 2);
    [...watchers].forEach((w) => w.fn());
    assert.deepEqual({ ...frame.states() }, { a: "failed", b: "in" });
    assert.equal(watchers.size, 1);
    frame.sync(false);
    assert.equal(watchers.size, 0);
    assert.equal(logs.length, 1);
});

test("a module that can't remove itself still loses everything it took from std", () => {
    const r = rig({ x: { mount(std) { std.every(1, () => {}); return () => { throw new Error("stuck"); }; } } });
    r.frame.sync(true);
    r.frame.sync(false);
    assert.deepEqual(kinds(r.std), []);
    assert.match(r.logs[0], /did not remove itself cleanly/);
});

test("the switches: off in the table, off in the option, and back on", () => {
    const m = { mount(std) { std.every(1, () => {}); return () => {}; } };
    const r = rig({ a: m, b: m }, [{ id: "a", on: false, css: false }, { id: "b", css: false }]);
    r.frame.sync(true);
    assert.deepEqual({ ...r.frame.states() }, { a: "off", b: "in" });
    r.off("b, c");
    assert.deepEqual({ ...r.frame.states() }, { a: "off", b: "off" });
    assert.deepEqual(kinds(r.std), []);
    r.off("");
    assert.equal(r.frame.states().b, "in");
    r.frame.stop();
    assert.deepEqual(kinds(r.std), []);
});

test("an old part goes only when every screen that replaces it is in", () => {
    const m = { mount: () => () => {} };
    const std = fakeStd();
    const frame = Frame.create({ std, shared: [], modules: [{ id: "a", css: false }, { id: "b", css: false, on: false }], places: { one: ["a"], both: ["a", "b"], none: [] }, load: (_id, ok) => ok(m) });
    frame.sync(true);
    assert.deepEqual(["one", "both", "none", "other"].map((p) => frame.covers(p)), [true, false, false, false]);
});

test("one screen draws inside another only while both are in", () => {
    const log = [];
    const std = fakeStd();
    const own = { preact: { render: (v, el) => log.push([v ? "draw" : "clear", el]) }, h: (type) => ({ type }) };
    let draw = null;
    const mods = {
        a: { mount: () => () => {}, Page: () => null },
        b: { mount: () => () => {}, fill: (name, fn) => { log.push(["fill", name]); draw = fn; return () => log.push(["out", name]); } },
    };
    let off = "a";
    const frame = Frame.create({ std: Object.create(std, { preact: { value: own.preact }, h: { value: own.h } }), shared: [], modules: [{ id: "a", css: false }, { id: "b", css: false }], places: {}, joins: [{ from: "a", to: "b", place: "b.x", what: "Page" }], load: (id, ok) => ok(mods[id.replace("./mp/", "")]), off: () => off });
    frame.sync(true);
    assert.deepEqual(log, []);
    off = "";
    frame.sync();
    assert.deepEqual(log, [["fill", "b.x"]]);
    draw("el")();
    frame.sync(false);
    assert.deepEqual(log, [["fill", "b.x"], ["draw", "el"], ["clear", "el"], ["out", "b.x"]]);
    assert.equal(frame.part("a"), null);
});

test("a module that loads after the room is gone is not mounted", () => {
    let ok = null;
    let mounted = 0;
    const std = fakeStd();
    const frame = Frame.create({ std, shared: [], modules: [{ id: "slow" }], load: (_id, f) => { ok = f; } });
    frame.sync(true);
    frame.sync(false);
    ok({ mount() { mounted += 1; return () => {}; } });
    assert.equal(mounted, 0);
});

test("the shared kit is there first, keeps the shared std, names the module that broke, and goes last", () => {
    const std = fakeStd();
    const logs = [];
    let current = null;
    let uses = 0;
    let stops = 0;
    const kit = { use(s) { current = s; uses += 1; s.css("mp/kit.css"); return () => { uses -= 1; }; } };
    const mount = (s) => { const off = kit.use(s); s.css("mp/a.css"); return off; };
    const mods = { "./mp/kit": kit, "./mp/motion": { stop() { stops += 1; } }, "./mp/a": { mount }, "./mp/b": { mount } };
    const seen = [];
    const frame = Frame.create({ std, modules: [{ id: "a" }, { id: "b" }], log: (l) => logs.push(l), defer: (f) => f(),
        load: (id, ok) => { seen.push(id); ok(mods[id]); } });
    frame.sync(true);
    assert.deepEqual(seen, ["./mp/kit", "./mp/motion", "./mp/a", "./mp/b"]);
    assert.equal(kinds(std).filter((k) => k === "css mp/a.css").length, 2, "a's own sheet once, and b's request for it");
    const drawn = current.h(function Row() { const e = new Error("bad row"); e.stack = "Error\n at coui://x/mp/kit.js:1\n at coui://x/mp/b.js:9"; throw e; });
    assert.equal(drawn.type(), null);
    assert.deepEqual({ ...frame.states() }, { a: "in", b: "failed" });
    assert.equal(logs.length, 1);
    [...std.live].find((h) => h.kind === "on screen").fn();
    assert.equal(stops, 1, "a screen change ends every animation");
    frame.sync(false);
    assert.equal(uses, 0);
    assert.deepEqual(kinds(std).filter((k) => !k.includes("kit")), []);
});

function wholeAddon(module, covers) {
    const context = vm.createContext({ setTimeout: (f) => f(), clearTimeout() {}, Promise, WeakMap, console });
    const read = (id) => {
        let out = null;
        context.define = (_d, f) => { out = f; };
        vm.runInContext(fs.readFileSync(path.join(root, id + ".js"), "utf8"), context);
        return out;
    };
    const frame = read("mp/index")();
    frame.MODULES.splice(0, frame.MODULES.length, { id: "test", css: false });
    Object.keys(frame.PLACES).forEach((p) => { frame.PLACES[p] = covers.includes(p) ? ["test"] : []; });
    frame.SHARED.splice(0);
    const files = { "./mp/store": read("mp/store")(), "./mp/test": module };
    const main = read("main")(read("racecontrol")(), (ids, ok) => ok(files[ids[0]]), frame);
    const on = {};
    const mounts = [];
    const logs = [];
    class Component { }
    const handle = { remove() {} };
    const std = {
        h: (type, props, ...kids) => ({ type, props, kids }), preact: { Component }, options: {}, option: (_k, d) => d,
        css: () => handle, every: () => handle, events: { on: () => handle },
        log: { info() {}, error: (l) => logs.push(l) },
        native: { available: false, state: "", plugin: () => ({ on: (n, f) => { on[n] = f; }, call: () => Promise.resolve(null) }) },
        ui: { mount: (area, C, props) => { const m = { area, C, props, remove() { mounts.splice(mounts.indexOf(m), 1); } }; mounts.push(m); return m; } },
    };
    main.load(std);
    const strip = (area) => { const m = mounts.find((x) => x.area === area && x.C.name === "Strip"); return m.C({ std, ...m.props }); };
    return { push: (doc) => on.state(doc), mounts, logs, strip };
}

const roomDoc = () => ({ room: { code: "ABCD" }, live: { phase: 2, me: "a", host_left: true, members: [{ id: "a", name: "Robin", host: false, connected: true }], notices: [] } });

test("the addon: the plain line shows until the link line is in, and again when that breaks or the room ends", () => {
    let draw = () => "new";
    const app = wholeAddon({ mount(std) { std.ui.mount("hub.top", () => draw(), { mine: true }); return () => {}; } }, ["strip.link"]);
    const mine = () => app.mounts.find((m) => m.props.mine);
    const before = app.mounts.length;
    assert.equal(mine(), undefined);
    app.push(roomDoc());
    assert.equal(mine().C(), "new");
    assert.equal(app.strip("hub.top"), null);
    assert.equal(app.strip("raceweekend.top"), null);
    const fine = roomDoc();
    fine.live.host_left = false;
    app.push(fine);
    assert.equal(app.strip("raceweekend.top"), null, "a room without trouble has no line");
    app.push({ room: null });
    assert.equal(app.mounts.length, before);
    app.push(roomDoc());
    draw = () => { throw new Error("boom"); };
    assert.equal(mine().C(), null);
    assert.equal(mine(), undefined);
    assert.ok(app.strip("hub.top"), "the plain line is back");
    assert.equal(app.logs.length, 1);
});

test("no sheet of the addon animates forever", () => {
    for (const dir of [root, path.join(root, "mp")])
        for (const f of fs.readdirSync(dir).filter((n) => n.endsWith(".css")))
            assert.doesNotMatch(fs.readFileSync(path.join(dir, f), "utf8"), /infinite/, f);
});

test("every module of the table has its files, and every file in mp/ is known", () => {
    const files = fs.readdirSync(path.join(root, "mp"));
    const shared = ["clock", "index", "kit", "motion", "native", "note", "place", "store", "table", "teams", "words"];
    for (const m of Frame.MODULES) {
        assert.ok(files.includes(m.id + ".js"), m.id);
        if (m.css !== false) assert.ok(files.includes(m.id + ".css"), m.id + ".css");
    }
    for (const ids of Object.values(Frame.PLACES))
        for (const id of ids) assert.ok(Frame.MODULES.some((m) => m.id === id), id);
    for (const f of files.filter((n) => n.endsWith(".js")))
        assert.ok(shared.includes(f.slice(0, -3)) || Frame.MODULES.some((m) => m.id === f.slice(0, -3)), f);
    const rust = fs.readFileSync(path.join(here, "../../../../../packages/core/src/games/f1_manager_24/multiplayer/host.rs"), "utf8");
    for (const f of files)
        assert.ok(rust.includes(`"ui/swofty/addons/swofty.f1m-multiplayer/mp/${f}"`), f + " is not in host.rs FILES, so the game would never get it");
});

test("the launcher has every file of the pages, also those outside mp/", () => {
    const addon = path.join(here, "..");
    const rust = fs.readFileSync(path.join(addon, "../../../../packages/core/src/games/f1_manager_24/multiplayer/host.rs"), "utf8");
    const files = (dir) => fs.readdirSync(path.join(addon, dir), { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? files(`${dir}/${e.name}`) : [`${dir}/${e.name}`]));
    const pages = files("ui");
    assert.ok(pages.includes("ui/swofty/addons/swofty.f1m-multiplayer/main.js"));
    assert.deepEqual(pages.filter((f) => !rust.includes(`addon_file!("${f}")`)), []);
});

test("screens change the game's components only through mp/native.js, asked for under one name", () => {
    for (const f of fs.readdirSync(path.join(root, "mp")).filter((n) => n.endsWith(".js") && n !== "native.js")) {
        const text = fs.readFileSync(path.join(root, "mp", f), "utf8");
        assert.doesNotMatch(text, /\.render = |proto(type)?\[[^\]]+\] = |replace\([\w.]+\.prototype/, f);
        for (const [, dep] of text.slice(0, text.indexOf("function")).matchAll(/"([^"]*native[^"]*)"/g)) assert.equal(dep, "./native", f);
    }
});

test("the bottom of the race view: chat, orders, live from the top, two at most, and only the lowest keeps its distance", () => {
    const parent = { list: [], insertBefore(el, next) { this.list.splice(this.list.indexOf(el), 1); this.list.splice(this.list.indexOf(next), 0, el); } };
    let poll = null;
    const stack = Frame.stacker({ events: { on: (_n, f) => { poll = f; return { remove() { poll = null; } }; } } });
    const mount = (id, area = "weekend.bottom") => {
        const el = { id, children: [], className: "swofty-mount", style: { display: "" }, parentNode: parent, get nextSibling() { return parent.list[parent.list.indexOf(el) + 1] || null; } };
        parent.list.push(el);
        const h = stack.add(id, area, { element: el, update() {}, remove() { parent.list.splice(parent.list.indexOf(el), 1); } });
        return { el, h };
    };
    const live = mount("live");
    const orders = mount("orders");
    const chat = mount("chat");
    const other = mount("chat", "hub");
    assert.equal(other.el.className, "swofty-mount");
    parent.list.splice(parent.list.indexOf(other.el), 1);
    assert.deepEqual(parent.list.map((x) => x.id), ["chat", "orders", "live"]);
    live.el.children = [{}];
    orders.el.children = [{}];
    poll();
    assert.deepEqual([orders.el.className, live.el.className, live.el.style.display], ["swofty-mount f1m-mp-stack-up", "swofty-mount", ""]);
    chat.el.children = [{}];
    poll();
    assert.deepEqual([chat, orders, live].map((x) => x.el.style.display), ["", "", "none"]);
    assert.deepEqual([chat, orders].map((x) => /stack-up/.test(x.el.className)), [true, false]);
    chat.el.children = [];
    poll();
    assert.equal(live.el.style.display, "");
    [chat, orders, live].forEach((x) => x.h.remove());
    assert.equal(poll, null);
});
