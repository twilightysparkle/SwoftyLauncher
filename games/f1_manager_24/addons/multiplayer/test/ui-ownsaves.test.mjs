import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";

const mp = path.join(path.dirname(fileURLToPath(import.meta.url)), "../ui/swofty/addons/swofty.f1m-multiplayer/mp");
const settle = async () => { for (let i = 0; i < 5; i++) await new Promise((r) => setImmediate(r)); };
const node = (nodeName, attributes, ...children) => ({ nodeName, attributes, children });
const LINE = "This save can't be overwritten now. Use New save instead.";
const at = (day, min = 0) => [0, 0, min, 20, day, 12, 2026];

// The game's save screen over a list of saves: save3 is the room's, save1 and save2 are the player's own careers.
function world(view = "TeamManagement") {
    const w = { state: null, watchers: [], sent: [], warned: [], saves: { autosave: at(20), save1: at(22), save2: at(10), save3: at(23) } };
    class _SaveFileInfo {
        render(props) {
            const saving = props.saveGameMode;
            return node("Panel", {}, node("div", { className: "SaveFileInfo_infoContainer" }, "text"),
                node("div", { className: "buttons" },
                    node("SimpleButton", { icon: "save.svg", label: saving ? "[LOADSAVE_OVERWRITE_DATA]" : "[LOADSAVE_LOADGAME]", onSelect: () => w.sent.push("ask"), disabled: false }),
                    node("SimpleButton", { icon: "bin.svg", label: "[LOADSAVE_DELETE]", onSelect: () => w.sent.push("delete"), disabled: false })));
        }
    }
    class _SaveDataPanel {
        render(props) {
            return node("Panel", {}, props.saveGameMode && node("SimpleButton", { label: "[LOADSAVE_NEWSAVE]", onSelect: () => w.sent.push("new") }));
        }
    }
    const decorate = (Class) => {
        class Decorated { render(props) { return node(Class, props); } }
        Object.defineProperty(Decorated, "name", { value: Class.name + " (Focusable)" });
        return Decorated;
    };
    const mods = { SaveFileInfo: decorate(_SaveFileInfo), SaveDataPanel: decorate(_SaveDataPanel) };
    w.stock = [_SaveFileInfo.prototype.render, _SaveDataPanel.prototype.render];
    w.classes = [_SaveFileInfo, _SaveDataPanel];
    const load = (id, ...deps) => {
        let out;
        vm.runInNewContext(fs.readFileSync(path.join(mp, id + ".js"), "utf8"), { define: (_d, f) => { out = f(...deps); }, Promise });
        return out;
    };
    w.module = load("ownsaves", load("native"));
    w.std = {
        h: node, screen: { view }, log: { warn: (...a) => w.warned.push(a) },
        game: {
            require: async (id) => ({ [id.split("/").pop()]: mods[id.split("/").pop()] }),
            data: { get: (ctx, prop, or) => (w.unreadable ? or : prop === "slotName" ? ctx[2] : w.saves[ctx[2]] ?? or) },
        },
    };
    w.store = {
        get: () => w.state,
        watch: (_s, fn) => { w.watchers.push(fn); return () => { w.watchers = w.watchers.filter((x) => x !== fn); }; },
    };
    w.set = (state) => { w.state = state; w.watchers.slice().forEach((f) => f(state)); };
    w.list = (saving = true) => {
        const filteredList = Object.keys(w.saves).map((slot) => ({ context: ["Save", "Saves", slot] }));
        return new _SaveDataPanel().render({ saveGameMode: saving }, { filteredList }).children[0];
    };
    w.info = (slot, saving = true) => {
        const panel = new _SaveFileInfo().render({ saveGameMode: saving, slotData: { context: ["Save", "Saves", slot] } }, {});
        const last = panel.children.at(-1);
        const locked = !last.attributes.className;
        const [main, bin] = (locked ? last.children[1] : last).children;
        return { line: locked ? last.children[0].children[0] : null, main, bin };
    };
    w.open = (slot) => !w.info(slot).main.attributes.disabled;
    return w;
}

const room = (more, host = false) => ({
    room: { code: "ABC", host, slot: "save3" },
    live: { me: "a", members: [{ id: "h", host: !host }, { id: "a", host }] },
    link: { state: "live" }, ...more,
});
async function mounted(state, view) {
    const w = world(view);
    w.state = state;
    w.stop = w.module.mount(w.std, w.store);
    await settle();
    w.list();
    return w;
}

test("a guest can't overwrite a career of their own, and reads why", async () => {
    for (const view of ["TeamManagement", "RaceWeekend"]) {
        const w = await mounted(room(), view);
        for (const own of ["save1", "save2", "autosave"]) {
            const { line, main, bin } = w.info(own);
            assert.equal(line, LINE);
            assert.equal(main.attributes.disabled, true);
            main.attributes.onSelect();
            assert.deepEqual(w.sent, [], "not even the question comes");
            assert.equal(bin.attributes.disabled, false, "deleting is the player's own choice");
        }
    }
});

test("the room's own save can be overwritten, unless the launcher doesn't name it", async () => {
    const w = await mounted(room());
    assert.equal(w.info("save3").line, null);
    w.info("save3").main.attributes.onSelect();
    assert.deepEqual(w.sent, ["ask"]);
    w.set(room({ room: { code: "ABC", host: false } }));
    assert.equal(w.open("save3"), false);
});

test("New save stays, and what it made can be overwritten", async () => {
    const w = await mounted(room());
    w.list().attributes.onSelect();
    assert.deepEqual(w.sent, ["new"]);
    assert.equal(w.open("save4"), false, "not there yet");
    w.saves.save4 = at(23, 30);
    w.list();
    assert.equal(w.open("save4"), true);
    assert.equal(w.open("save1"), false);
    w.list().attributes.onSelect();
    w.saves.save5 = at(23, 50);
    w.list();
    assert.deepEqual([w.open("save4"), w.open("save5")], [true, true]);
});

test("a save that only shows up late, two at once or one without the room's save listed is not taken for a new one", async () => {
    const late = await mounted(room());
    late.list().attributes.onSelect();
    late.saves.save7 = at(15);
    late.list();
    assert.equal(late.open("save7"), false);
    const two = await mounted(room());
    two.list().attributes.onSelect();
    Object.assign(two.saves, { save7: at(24), save8: at(25) });
    two.list();
    assert.deepEqual([two.open("save7"), two.open("save8")], [false, false]);
    const part = await mounted(room());
    delete part.saves.save3;
    part.list().attributes.onSelect();
    part.saves.save7 = at(24);
    part.list();
    assert.equal(part.open("save7"), false);
    const unasked = await mounted(room());
    unasked.saves.save7 = at(24);
    unasked.list();
    assert.equal(unasked.open("save7"), false);
});

test("while it isn't sure that the room's career is the one open, nothing can be overwritten", async () => {
    const w = await mounted(room());
    w.list().attributes.onSelect();
    w.saves.save4 = at(23, 30);
    w.list();
    assert.equal(w.open("save4"), true);
    const held = room();
    held.live.career_held = true;
    const all = (...slots) => slots.map(w.open);
    w.set(held);
    assert.deepEqual(all("save1", "save3", "save4"), [false, false, false]);
    assert.equal(w.info("save3").line, LINE);
    w.list().attributes.onSelect();
    assert.deepEqual(w.sent, ["new", "new"], "New save stays");
    w.saves.save5 = at(23, 50);
    w.list();
    assert.equal(w.open("save5"), false);
    w.set(room({ live: null, link: { state: "down" } }));
    assert.deepEqual(all("save1", "save3"), [false, false], "a lost link changes nothing");
    w.set(room());
    w.list();
    assert.deepEqual(all("save1", "save3", "save4", "save5"), [false, true, true, false], "a save made meanwhile may be theirs");
    w.set(held);
    w.set({ room: null, live: null, link: null });
    assert.deepEqual(all("save1", "save3", "save4"), [false, false, false], "the room's career can still be open after the room");
});

test("the host, a player without a room and the load screen keep the game's own buttons", async () => {
    for (const state of [room({}, true), null, { room: null, live: null, link: null }]) {
        const w = await mounted(state);
        assert.deepEqual([w.open("save1"), w.info("save1").line], [true, null]);
    }
    const w = await mounted(room());
    assert.deepEqual([w.info("save1", false).line, w.info("save1", false).main.attributes.disabled], [null, false]);
});

test("a lost link, a closed room and a left one change nothing: the game still has the room's career", async () => {
    const w = await mounted(room());
    for (const state of [room({ link: { state: "down" } }), room({ live: null }), room({ live: null, link: { state: "closed" } }), { room: null, live: null, link: null }]) {
        w.set(state);
        assert.equal(w.open("save1"), false);
    }
});

test("a save whose name can't be read is not overwritten", async () => {
    const w = await mounted(room());
    w.unreadable = true;
    assert.equal(w.open("save3"), false);
});

test("it goes without a trace, and a game version without these parts is left alone", async () => {
    const w = await mounted(room());
    w.stop();
    assert.deepEqual(w.classes.map((c) => c.prototype.render), w.stock);
    assert.equal(w.watchers.length, 0);
    const other = world();
    other.state = room();
    other.std.game.require = async () => ({});
    other.module.mount(other.std, other.store)();
    const front = world("Frontend");
    front.state = room();
    front.module.mount(front.std, front.store)();
    assert.equal(front.watchers.length, 0);
});

test("the page brings it with a room only, keeps it after the room and removes it at the end", async () => {
    const w = world();
    let Frame;
    vm.runInNewContext(fs.readFileSync(path.join(mp, "index.js"), "utf8"), { define: (_d, f) => { Frame = f(); }, Promise, WeakMap, setTimeout, clearTimeout });
    const log = [];
    const frame = Frame.create({
        std: w.std, store: w.store, act: {}, shared: [], places: {}, joins: [],
        modules: Frame.MODULES.filter((m) => m.id === "ownsaves"),
        load: (_id, ok) => ok(w.module), log: (line) => log.push(line),
    });
    frame.sync(false);
    await settle();
    assert.equal(frame.states().ownsaves, "out");
    w.state = room();
    frame.sync(true);
    await settle();
    assert.equal(w.open("save1"), false);
    w.set({ room: null, live: null, link: null });
    frame.sync(false);
    assert.equal(w.open("save1"), false);
    frame.stop();
    assert.equal(w.open("save1"), true);
    assert.deepEqual(log, []);
});
