import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";
import { speedSign } from "./layer-module.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const source = fs.readFileSync(path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer/mp/native.js"), "utf8");
const EMPTY = Object.freeze([]);
const h = (nodeName, attributes, ...children) => ({ nodeName, attributes: attributes || {}, children: children.length ? children : EMPTY, key: attributes?.key });

// A module table and hand-mounted instances: enough to see what a wrapped component draws and that it is put back.
function world(modules = {}, view = "TeamManagement") {
    let factory = null;
    const layers = [];
    const mounted = [];
    const document = {
        getElementsByTagName: () => mounted.map((c) => ({ _component: c })),
        getElementsByClassName: () => [{ children: layers }],
    };
    vm.runInNewContext(source, { define: (_deps, f) => { factory = f; }, Promise, document });
    const Native = factory();
    const warned = [];
    const std = { h, screen: { view }, log: { warn: (t) => warned.push(t) }, game: { require: async (id) => modules[id] || null } };
    const mount = (Class, props) => {
        const c = new Class();
        Object.assign(c, { props, state: {}, base: {}, draws: 0 });
        c.forceUpdate = () => { c.draws += 1; c.drawn = c.render(c.props, c.state, {}); };
        c.forceUpdate();
        mounted.push(c);
        return c;
    };
    return { Native, n: Native.create(std), std, warned, mount, layers };
}

const label = () => class Label { render(props) { return h("div", { className: "Label_root" }, h("span", { className: "Label_text" }, this.props.text + "/" + props.text)); } };
const text = (c) => c.drawn.children[0].children[0];

test("changed props reach the drawing, the instance keeps the game's own, and remove puts the class back", async () => {
    const Label = label();
    const stock = Label.prototype.render;
    const w = world({ m: { Label } });
    const props = Object.freeze({ text: "CONTINUE" });
    const c = w.mount(Label, props);
    const x = w.n.wrap("m", "Label", { props: (p) => Object.assign(p, { text: "READY" }) });
    assert.equal(await x.ready, true);
    assert.equal(text(c), "READY/READY", "an instance that was already on screen is redrawn");
    assert.equal(c.props, props);
    w.n.remove();
    assert.equal(Label.prototype.render, stock);
    assert.equal(text(c), "CONTINUE/CONTINUE");
    assert.equal(w.Native.wrapped().length, 0);
});

test("when limits a wrap to the instances it names", async () => {
    const Label = label();
    const w = world({ m: { Label } });
    const a = w.mount(Label, { text: "a" });
    const b = w.mount(Label, { text: "b" });
    await w.n.wrap("m", "Label", { when: (p) => p.text === "b", props: () => ({ text: "x" }) }).ready;
    assert.equal(text(a), "a/a");
    assert.equal(text(b), "x/x");
});

test("a failing wrap leaves the game's drawing, is logged once and stops after three", async () => {
    const Label = label();
    const w = world({ m: { Label } });
    const c = w.mount(Label, { text: "a" });
    let calls = 0;
    const x = w.n.wrap("m", "Label", { render: () => { calls += 1; throw new Error("ours"); } });
    await x.ready;
    for (let i = 0; i < 5; i++) c.forceUpdate();
    assert.equal(text(c), "a/a");
    assert.equal(calls, 3);
    assert.equal(x.state(), "failed");
    assert.equal(w.warned.length, 1);
});

test("props the game's drawing cannot take fall back to its own props, and its own errors still come through", async () => {
    class Fussy { render(p) { if (!p.list) throw new Error("stock"); return h("div", null, p.list.length); } }
    const w = world({ m: { Fussy } });
    const c = w.mount(Fussy, { list: [1, 2] });
    await w.n.wrap("m", "Fussy", { props: () => ({}) }).ready;
    assert.equal(c.drawn.children[0], 2);
    c.props = {};
    assert.throws(() => c.forceUpdate(), /stock/);
});

test("two wraps of one component stack and can go in any order", async () => {
    const Label = label();
    const stock = Label.prototype.render;
    const w = world({ m: { Label } });
    const c = w.mount(Label, { text: "a" });
    const other = w.Native.create(w.std);
    const mark = (name) => ({ render: (v) => w.Native.append(v, h("i", { key: name, className: name })) });
    await w.n.wrap("m", "Label", mark("one")).ready;
    await other.wrap("m", "Label", mark("two")).ready;
    assert.equal(c.drawn.children.length, 3);
    w.n.remove();
    assert.deepEqual(Array.from(c.drawn.children, (v) => v.attributes.className), ["Label_text", "two"]);
    other.remove();
    assert.equal(c.drawn.children.length, 1);
    assert.equal(Label.prototype.render, stock);
});

test("someone who patched after us is left in place and still works after our removal", async () => {
    const Label = label();
    const w = world({ m: { Label } });
    const c = w.mount(Label, { text: "a" });
    await w.n.wrap("m", "Label", { props: () => ({ text: "x" }) }).ready;
    const ours = Label.prototype.render;
    const later = function (...a) { return ours.apply(this, a); };
    Label.prototype.render = later;
    w.n.remove();
    assert.equal(Label.prototype.render, later);
    assert.equal(text(c), "a/a");
});

test("removing before the module arrives, a missing module and a function component change nothing", async () => {
    const Label = label();
    const stock = Label.prototype.render;
    const w = world({ m: { Label, Plain: () => null } });
    const early = w.n.wrap("m", "Label", { props: () => ({}) });
    early.remove();
    assert.equal(await early.ready, false);
    assert.equal(Label.prototype.render, stock);
    assert.equal(await w.n.wrap("gone", "Label", {}).ready, false);
    assert.equal(await w.n.wrap("m", "Plain", {}).ready, false);
    assert.equal(w.warned.length, 2);
    w.n.remove();
    assert.equal(await w.n.wrap("m", "Label", {}).ready, false, "a closed helper wraps nothing");
});

test("inner reaches the class behind a Focusable export", async () => {
    const Label = label();
    class Outer { render(p) { return h(Label, p); } }
    Object.defineProperty(Outer, "name", { value: "Label (Focusable)" });
    const w = world({ m: { Label: Outer } });
    const c = w.mount(Label, { text: "a" });
    await w.n.wrap("m", "Label", { inner: true, props: () => ({ text: "x" }) }).ready;
    assert.equal(text(c), "x/x");
});

test("a class whose instances carry their own render is wrapped where that render ends up", async () => {
    const Label = label();
    class Data extends Label { render = (p) => super.render(p); }
    Object.defineProperty(Data, "name", { value: "Label (DataStoreComponent)" });
    const w = world({ m: { Label: Data } });
    const c = w.mount(Data, { text: "a" });
    await w.n.wrap("m", "Label", { props: () => ({ text: "x" }) }).ready;
    assert.equal(text(c), "x/x");
    w.n.remove();
    assert.equal(text(c), "a/a");
});

test("tree helpers never change the tree they are given", () => {
    const { Native } = world();
    const leaf = Object.freeze(h("b", Object.freeze({ className: "leaf" })));
    const tree = Object.freeze(h("div", null, leaf, "text"));
    const next = Native.inside(tree, "leaf", (v) => Native.append(Native.addClass(v, "mp"), h("i")));
    assert.equal(Native.find(next, "mp").children.length, 1);
    assert.equal(leaf.attributes.className, "leaf");
    assert.equal(EMPTY.length, 0);
    assert.equal(Native.inside(tree, "absent", () => null), tree);
});

test("the screen watcher names screens, survives its own error and lets go", async () => {
    const heard = new Set();
    const nav = { onChange: { add: (f) => heard.add(f), remove: (f) => heard.delete(f) }, get: () => 1 };
    const w = world({ "project/utils/TeamManagementNavigation": nav, "project/data/TeamScreens": { ScreenID: { 1: "Dashboard", 2: "Inbox" } } });
    const seen = [];
    await w.n.watchScreen((s) => { seen.push([s.previous, s.name]); throw new Error("ours"); }).ready;
    heard.forEach((f) => f({ screenID: 2 }));
    assert.deepEqual(seen, [[null, "Dashboard"], ["Dashboard", "Inbox"]]);
    w.n.remove();
    assert.equal(heard.size, 0);
});

test("the tutorial's layer counts as open only while it says something", () => {
    for (const [shows, open] of [[[], false], [["TutorialsModule_root"], false], [["TutorialComms_root"], true], [["HelpScreen_root"], true]]) {
        const w = world();
        w.layers.push({ getAttribute: () => "9", getElementsByClassName: (name) => (shows.includes(name) ? [{}] : []) });
        assert.equal(w.n.dialogOpen(), open, String(shows));
    }
});

test("a dialog layer counts as open, a toast layer does not", () => {
    const w = world();
    assert.equal(w.n.dialogOpen(), false);
    w.layers.push({ getAttribute: () => "12" });
    assert.equal(w.n.dialogOpen(), false);
    w.layers.push({ getAttribute: () => "10" });
    assert.equal(w.n.dialogOpen(), true);
});

test("of the layers without a priority only the speed sign's is nothing of the game", () => {
    const w = world();
    w.layers.push(speedSign());
    assert.equal(w.n.dialogOpen(), false);
    assert.equal(w.Native.covered(), false);
    w.layers.push({ className: "Layer_root Staff_popupMouseEvents", classList: { contains: () => false }, getAttribute: () => null });
    assert.equal(w.n.dialogOpen(), true);
    assert.equal(w.Native.covered(), true);
    assert.equal(w.Native.named(w.Native.cover()), "layer Staff_popupMouseEvents, priority none");
});

test("menus, dialogs and help pages cover the screen, the saving line and toasts don't", () => {
    const at = (priority, ...shows) => ({ getAttribute: () => String(priority), getElementsByClassName: (name) => (shows.includes(name) ? [{}] : []) });
    for (const [layer, covers, open] of [[at(0), true, true], [at(2), false, true], [at(5), true, true], [at(7), true, true], [at(9, "HelpScreen_root"), true, true], [at(9), false, false], [at(11), true, true], [at(12), false, false]]) {
        const w = world();
        w.layers.push(speedSign(), layer);
        assert.equal(w.Native.covered(), covers, layer.getAttribute());
        assert.equal(w.n.dialogOpen(), open, layer.getAttribute());
    }
});

test("a wrap can draw with another state without changing the instance's own", async () => {
    class Label { render(_props, state) { return h("div", {}, h("span", {}, String(state.on))); } }
    const w = world({ m: { Label } });
    const c = w.mount(Label, {});
    w.n.wrap("m", "Label", { state: (s) => Object.assign(s, { on: true }) });
    await new Promise(setImmediate);
    assert.equal(text(c), "true");
    assert.deepEqual(c.state, {});
    w.n.remove();
    assert.equal(text(c), "undefined");
});

test("a wrap whose state breaks the game's drawing gives way to the game's own, and is off after three times", async () => {
    class Label { render(_props, state) { if (state.on === null) throw new Error("broken"); return h("div", {}, h("span", {}, "" + state.on + this.state.on)); } }
    const w = world({ m: { Label } });
    const c = w.mount(Label, {});
    c.state = { on: 1 };
    const own = c.state;
    const x = w.n.wrap("m", "Label", { state: () => ({ on: null }) });
    await new Promise(setImmediate);
    assert.equal(text(c), "11");
    assert.equal(c.state, own);
    c.forceUpdate();
    c.forceUpdate();
    assert.equal(text(c), "11");
    assert.equal(x.state(), "failed");
});

test("the game's drawing reads the wrap's state from this.state as well", async () => {
    class Label { render(_props, state) { return h("div", {}, h("span", {}, state.on + this.state.on)); } }
    const w = world({ m: { Label } });
    const c = w.mount(Label, {});
    c.state = { on: "a" };
    w.n.wrap("m", "Label", { state: (s) => Object.assign(s, { on: "b" }) });
    await new Promise(setImmediate);
    assert.equal(text(c), "bb");
    assert.deepEqual(c.state, { on: "a" });
});

test("a mark the core left on a render it wrapped is still there under a wrap", async () => {
    const Label = label();
    Label.prototype.render.__swofty = true;
    const w = world({ m: { Label } });
    await w.n.wrap("m", "Label", {}).ready;
    assert.equal(Label.prototype.render.__swofty, true);
});
