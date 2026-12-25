import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";
import { nativeModule } from "./native-module.mjs";

const mp = path.join(path.dirname(fileURLToPath(import.meta.url)), "../ui/swofty/addons/swofty.f1m-multiplayer/mp");
const source = fs.readFileSync(path.join(mp, "popups.js"), "utf8");
const plain = (x) => JSON.parse(JSON.stringify(x));
const flush = async () => { for (let i = 0; i < 20; i++) await Promise.resolve(); };
const h = (nodeName, attributes, ...children) => ({ nodeName, attributes: attributes || undefined, children });

const rating = (about, sub, now, day = 45745) => ({ id: `${day}.9.${about}.${sub}`, day, type: 9, about, sub, rating: now });
const design = { id: "45745.1.4.33", day: 45745, type: 1, about: 4, sub: 33, rating: null };
const room = (popups, live = {}) => ({ room: { code: "F1-TEST" }, link: { state: "live" }, live: { race: null, days: null, popups, ...live } });

async function mounted(first, { view = "TeamManagement", values = {} } = {}) {
    let made = null;
    let seq = 0;
    const timers = new Map();
    vm.runInNewContext(source, {
        define: (_d, f) => { made = f(nativeModule()); }, Promise,
        setTimeout: (fn, ms) => { timers.set(++seq, { fn, ms }); return seq; }, clearTimeout: (id) => timers.delete(id),
    });
    const run = (which) => [...timers].filter(([, t]) => which(t)).forEach(([id, t]) => { if (timers.delete(id)) t.fn(); });
    const later = () => run(() => true);
    const DS = { "Staff/201/PerformanceRating/val": 82, "Staff/211/PerformanceRating/val": 70, "Parts/Types/4/Designs/33/nameShort": "FW2", "Buildings/31/buildingName": "Factory", "Buildings/52/buildingName": "Helipad", "MainHud/advancing": false, ...values };
    const listeners = new Map();
    const data = {
        getValue: (c, k) => DS[c.concat(k).join("/")],
        getPropertyListener: (c, k, fn) => { listeners.set(++seq, { at: c.concat(k).join("/"), fn }); return seq; },
        releaseListener: (id) => listeners.delete(id),
        setValue: () => { throw new Error("nothing is written to the game"); },
    };
    const events = [];
    // Like the game's Preact: one of the same component at the same place stays the one it was. The game's pop-ups read
    // what they are about only when they come, and close only once.
    const screen = { now: null, layer: false, mounts: 0 };
    class Mounted {
        constructor(vnode) {
            screen.mounts += 1;
            this.nodeName = vnode.nodeName;
            this.key = vnode.key;
            this.props = vnode.attributes;
            this.data = vnode.attributes;
            this.closed = false;
        }
        close() {
            if (this.closed)
                return;
            this.closed = true;
            this.props.onClose();
        }
    }
    const put = (tree) => {
        screen.layer = !!tree;
        const v = tree && tree.children[0];
        if (!v)
            screen.now = null;
        else if (screen.now && screen.now.nodeName === v.nodeName && screen.now.key === v.key)
            screen.now.props = v.attributes;
        else
            screen.now = new Mounted(v);
    };
    const component = (type) => type <= 2 ? "design" : type === 3 || type === 9 ? "staff" : "building";
    // The parts of the game's own component that matter: its queue of one, its layer and what it makes a pop-up with.
    class FanfareDialogsModule {
        constructor() {
            this.state = { fanfareCount: 0, showFanfare: false, isTopLevelScreen: true };
            this.props = {};
            this.closeFanfare = () => events.push("CloseFanfare");
            this.generateFanfareComponent = (type, items, sub) => h(component(type), { fanfareType: type, items, subReferenceID: sub, onClose: this.closeFanfare });
        }
        render(_props, state) { return state.fanfareCount > 0 && state.isTopLevelScreen ? h("layer", {}, state.showFanfare && state.fanfareVNode) : null; }
        forceUpdate() { put(this.render(this.props, this.state)); }
    }
    const stock = FanfareDialogsModule.prototype.render;
    const game = new FanfareDialogsModule();
    const told = [];
    const errors = [];
    const std = {
        screen: { view }, h, log: { warn: (...a) => errors.push(a.join(" ")) },
        game: { require: async (id) => ({ "project/modules/fanfareModule/FanfareDialogsModule": { FanfareDialogsModule }, "common/core/DataStore": data }[id] || null) },
    };
    let now = first;
    let watcher = null;
    const store = { get: () => now, watch: (select, fn) => { watcher = () => fn(select(now)); return () => { watcher = null; }; } };
    const stop = made.mount(std, store, { popup: (a) => told.push(plain(a).id) });
    await flush();
    const drawn = () => { game.forceUpdate(); run((t) => t.ms === 0); return screen.now; };
    const about = () => { const f = drawn(); return f && plain([f.data.fanfareType, f.data.items, f.data.subReferenceID]); };
    return { game, screen, told, errors, events, stop, DS, listeners, timers, later, drawn, about, untouched: () => FanfareDialogsModule.prototype.render === stock,
        advancing: (on) => { DS["MainHud/advancing"] = on; [...listeners.values()].forEach((l) => l.fn(on)); },
        set: (s) => { now = s; if (watcher) watcher(); } };
}

test("a guest's pop-ups are the game's own, one after another, and the room hears of each that was closed", async () => {
    const t = await mounted(room([design, rating(201, 2, 82)]));
    assert.deepEqual(t.about(), [1, [4], 33]);
    t.drawn().close();
    assert.deepEqual(t.about(), [9, [201], 2]);
    t.drawn().close();
    assert.equal(t.about(), null);
    assert.deepEqual(t.told, [design.id, "45745.9.201.2"]);
    assert.deepEqual([t.events, t.errors, t.timers.size], [[], [], 0], "the game never hears that one of its own was closed");
});

const building = (type, about) => ({ id: `45745.${type}.${about}.-1`, day: 45745, type, about, sub: -1, rating: null });

test("two of the same component after each other are each a new one, with their own data and their own end", async () => {
    for (const [one, two] of [[rating(201, 2, 82), rating(211, -1, 70)], [building(4, 31), building(5, 52)], [building(5, 31), building(5, 52)]]) {
        const t = await mounted(room([one, two]));
        assert.deepEqual(t.about(), [one.type, [one.about], one.sub]);
        t.drawn().close();
        assert.deepEqual([t.screen.now, t.screen.layer], [null, true], "nothing is drawn between the two, and the layer stays");
        assert.deepEqual(t.about(), [two.type, [two.about], two.sub]);
        t.drawn().close();
        assert.equal(t.about(), null);
        assert.deepEqual([t.told, t.screen.mounts, t.screen.layer, t.timers.size, t.errors], [[one.id, two.id], 2, false, 0, []]);
    }
});

test("ours after one of the game's own of the same component is a new one too, and so is the game's after ours", async () => {
    const t = await mounted(room([]));
    const own = (about) => { t.game.state = { ...t.game.state, fanfareCount: 1, showFanfare: true, fanfareVNode: t.game.generateFanfareComponent(9, [about], 1) }; };
    own(230);
    t.drawn();
    t.set(room([rating(201, 2, 82)]));
    assert.deepEqual(t.about(), [9, [230], 1]);
    t.drawn().close();
    assert.deepEqual([t.events, t.told], [["CloseFanfare"], []]);
    t.game.state = { ...t.game.state, fanfareCount: 0, showFanfare: false };
    assert.deepEqual(t.about(), [9, [201], 2]);
    // The game clears its place first, but its Preact draws the layer's content only after the new one is set.
    own(231);
    assert.deepEqual(t.about(), [9, [231], 1]);
    t.game.state = { ...t.game.state, fanfareCount: 0, showFanfare: false };
    assert.deepEqual(t.about(), [9, [201], 2], "one that was cut off comes again whole");
    t.drawn().close();
    assert.equal(t.about(), null);
    assert.deepEqual([t.told, t.timers.size, t.errors], [["45745.9.201.2"], 0, []]);
});

test("a late end of one never closes the next", async () => {
    const t = await mounted(room([rating(201, 2, 82), rating(211, -1, 70)]));
    const end = t.drawn().props.onClose;
    end();
    assert.deepEqual(t.about(), [9, [211], -1]);
    end();
    assert.deepEqual(t.about(), [9, [211], -1]);
    assert.deepEqual(t.told, ["45745.9.201.2"]);
});

test("taken out between two, it leaves nothing behind", async () => {
    const t = await mounted(room([rating(201, 2, 82), rating(211, -1, 70)]));
    t.drawn().close();
    assert.equal(t.timers.size, 1);
    t.stop();
    assert.deepEqual([t.timers.size, t.about(), t.untouched()], [0, null, true]);
});

test("a closed pop-up stays closed while the room still names it, and the room is told again", async () => {
    const t = await mounted(room([rating(201, 2, 82)]));
    t.drawn().close();
    t.set(room([rating(201, 2, 82)]));
    assert.equal(t.about(), null);
    assert.equal(t.told.length, 2);
    t.set(room([]));
    assert.equal(t.told.length, 2);
});

test("they wait for the days on the strip, a session and a link that is gone", async () => {
    for (const live of [{ days: { run: 7, from: 1, day: 2, running: true } }, { race: { stage: 2 } }]) {
        const t = await mounted(room([rating(201, 2, 82)], live));
        assert.equal(t.about(), null);
        t.set(room([rating(201, 2, 82)]));
        assert.deepEqual(t.about(), [9, [201], 2]);
    }
    const t = await mounted({ ...room([rating(201, 2, 82)]), link: { state: "closed" } });
    assert.equal(t.about(), null);
});

test("the game's own pop-up comes first, and only a page that has them shows any", async () => {
    const t = await mounted(room([rating(201, 2, 82)]));
    t.game.state = { ...t.game.state, fanfareCount: 1, showFanfare: true, fanfareVNode: h("staff", { fanfareType: 3, items: [7], subReferenceID: 0 }) };
    assert.deepEqual(t.about(), [3, [7], 0]);
    t.game.state = { ...t.game.state, fanfareCount: 0, showFanfare: false };
    assert.deepEqual(t.about(), [9, [201], 2]);
    t.game.state = { ...t.game.state, isTopLevelScreen: false };
    assert.equal(t.about(), null);
});

test("a rating the game doesn't show is never told", async () => {
    const t = await mounted(room([rating(201, 2, 83), rating(211, -1, 70)]));
    assert.deepEqual(t.about(), [9, [211], -1]);
    t.drawn().close();
    assert.equal(t.about(), null);
    t.DS["Staff/201/PerformanceRating/val"] = 83;
    t.later();
    assert.deepEqual(t.about(), [9, [201], 2], "the career's data can come a moment later");
    const never = await mounted(room([rating(201, 2, 90)]));
    for (let i = 0; i < 12; i++)
        never.later();
    assert.equal(never.about(), null);
    assert.deepEqual([never.told, never.timers.size], [["45745.9.201.2"], 0]);
});

test("ours are silent once this game runs days itself", async () => {
    const t = await mounted(room([design, rating(201, 2, 82)]));
    t.advancing(true);
    assert.equal(t.about(), null);
    t.advancing(false);
    t.set(room([design, rating(201, 2, 82)]));
    assert.equal(t.about(), null);
    assert.deepEqual([...new Set(t.told)].sort(), [design.id, "45745.9.201.2"].sort());
});

test("unknown pop-ups and older rooms show nothing", async () => {
    for (const popups of [undefined, null, "x", [null, {}, { ...design, type: 8 }, { ...design, type: "toString" }, rating(201, 0, 82), rating(201, 2, null)]]) {
        const t = await mounted(room(popups));
        assert.equal(t.about(), null);
        assert.deepEqual([t.told, t.errors, t.timers.size], [[], [], 0]);
    }
    const race = await mounted(room([design]), { view: "RaceWeekend" });
    assert.equal(race.about(), null);
});

test("taken out, it leaves nothing behind", async () => {
    const t = await mounted(room([design, rating(201, 2, 90)]));
    assert.equal(t.untouched(), false);
    t.stop();
    assert.equal(t.about(), null);
    assert.deepEqual([t.listeners.size, t.timers.size, t.told], [0, 0, []]);
    assert.equal(t.untouched(), true);
    t.set(room([design]));
    assert.equal(t.about(), null);
});
