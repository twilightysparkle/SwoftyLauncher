import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";
import { createStage } from "./ui-rules-stage.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer");
const PRESS = { inputName: "UI_Cancel", button: { isPressed: () => true } };

// One screen inside the product's frame, whether its switch is on or not.
async function screen(id, room, { deaf = false } = {}) {
    const stage = createStage({ room: JSON.parse(fs.readFileSync(path.join(here, "rooms", room + ".json"), "utf8")) });
    const made = {};
    const load = (n) => {
        if (n in made)
            return made[n];
        let out = null;
        stage.context.define = (deps, f) => { out = f(...deps.map((d) => load(d.replace("./", "")))); };
        vm.runInContext(fs.readFileSync(path.join(root, "mp", n + ".js"), "utf8"), stage.context, { filename: n });
        return (made[n] = out);
    };
    stage.useStore(load("store"));
    const blockers = new Set();
    const layers = new Set();
    const parts = {
        "common/core/Input": { onShouldBlockInput: { add: (f) => blockers.add(f), remove: (f) => blockers.delete(f) }, isTextInputOccurring: () => false },
        "common/core/InputTypes": { InputName: { Cancel: "UI_Cancel", Select: "UI_Select" } },
        "common/components/ModalLayer": { ModalLayer: class extends stage.preact.Component { render(props) { return stage.std.h("div", null, props.children); } } },
        "common/components/FDiv": { FDiv: class extends stage.preact.Component {
            componentDidMount() { layers.add(this); }
            componentWillUnmount() { layers.delete(this); }
            render(props) { return stage.std.h("div", { className: props.rootClassName }, props.children); }
        } },
    };
    // The game's parts the kit draws with, each as one plain element.
    for (const [, id, name] of fs.readFileSync(path.join(root, "mp/kit.js"), "utf8").matchAll(/\["(project\/[^"]+)", "([A-Z]\w+)"\]/g))
        parts[id] = Object.assign(parts[id] || {}, { [name]: class extends stage.preact.Component {
            render(p) { return stage.std.h("div", { className: p.rootClassName, onClick: p.disabled ? undefined : p.onSelect }, p.children); }
        } });
    if (deaf)
        ["common/core/Input", "common/core/InputTypes"].forEach((n) => { parts[n] = {}; });
    const state = { broken: false };
    const h = (...a) => { if (state.broken) throw new Error("drawing failed"); return stage.std.h(...a); };
    const game = Object.assign({}, stage.std.game, { require: (n) => (parts[n] ? Promise.resolve(parts[n]) : stage.std.game.require(n)), peek: (n) => parts[n] || stage.std.game.peek(n) });
    const std = Object.create(stage.std, { h: { value: h }, game: { value: game } });
    const before = stage.left();
    const Index = load("index");
    const known = Index.MODULES.find((m) => m.id === id);
    const frame = Index.create({ std, store: stage.store, act: stage.act, off: () => "", defer: (f) => f(), log: () => { },
        modules: [Object.assign({}, known, { on: true })], load: (n, ok) => ok(load(n.replace("./mp/", ""))) });
    frame.sync(true);
    await stage.run(3000);
    const find = (cls, n = stage.document.body) => {
        if (n.nodeType === 1 && (" " + n.className + " ").includes(" " + cls + " "))
            return n;
        for (const c of n.childNodes || []) {
            const hit = find(cls, c);
            if (hit)
                return hit;
        }
        return null;
    };
    return {
        escape() { stage.context.window.dispatchEvent({ type: "keydown", keyCode: 27, preventDefault() { }, stopPropagation() { }, stopImmediatePropagation() { } }); },
        stage, frame, find, state, before, blockers,
        open(p) { const el = find(p.open); (p.inner ? el.childNodes[0] : el).click(); },
        cancel() {
            if ([...blockers].map((f) => f(PRESS)).some(Boolean))
                return;
            [...layers].reverse().some((l) => l.props.handleInput && l.props.handleInput(PRESS));
        },
    };
}

// Deals are a screen of the hub now, which the game itself leaves: ui-deals.test.mjs.
const PAGES = [
    { id: "chat", room: "chat", open: "mp-chat-entry", inner: true, page: "mp-chat-panel" },
];

for (const p of PAGES) {
    test(p.id + ": Escape or B closes the page", async () => {
        const s = await screen(p.id, p.room);
        s.open(p);
        await s.stage.run(1000);
        assert.ok(s.find(p.page), "it is open");
        for (let i = 0; i < 3 && s.find(p.page); i++) {
            s.cancel();
            await s.stage.run(1000);
        }
        assert.equal(s.find(p.page), null);
        s.frame.stop();
    });
    test(p.id + ": a page that can't be drawn goes, with every key it held", async () => {
        const s = await screen(p.id, p.room);
        s.open(p);
        await s.stage.run(1000);
        s.state.broken = true;
        s.stage.set(JSON.parse(fs.readFileSync(path.join(here, "rooms", "alone.json"), "utf8")));
        await s.stage.run(3000);
        assert.equal(s.frame.states()[p.id], "failed");
        assert.equal(s.find(p.page), null);
        assert.equal(s.blockers.size, 0);
        s.frame.stop();
        await s.stage.run(1000);
        assert.deepEqual(s.stage.left(), s.before);
    });
}

for (const p of PAGES)
    test(p.id + ": Escape closes the page in a game version without the input module we know", async () => {
        const s = await screen(p.id, p.room, { deaf: true });
        s.open(p);
        await s.stage.run(1000);
        assert.ok(s.find(p.page), "it is open");
        for (let i = 0; i < 3 && s.find(p.page); i++) {
            s.escape();
            await s.stage.run(1000);
        }
        assert.equal(s.find(p.page), null);
        s.frame.stop();
    });
