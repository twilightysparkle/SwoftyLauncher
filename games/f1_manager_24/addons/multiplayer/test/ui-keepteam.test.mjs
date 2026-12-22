import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const mp = path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer/mp");
const read = (id) => fs.readFileSync(path.join(mp, id + ".js"), "utf8");
const settle = async () => { for (let i = 0; i < 5; i++) await new Promise((r) => setImmediate(r)); };

const node = (nodeName, attributes, ...children) => ({ nodeName, attributes, children });
const button = (icon, label, onSelect) => node("SimpleButton", { icon, label, onSelect });
const SWITCH = ["img/icons/swap.svg", "[TEAMPRINCIPAL_SWITCH_TEAM]", "switch"];

function world(view = "TeamManagement") {
    const w = { watchers: [], warned: [], state: null };
    class Target {
        render() {
            return node("Fanfare", { title: "[T]", buttons: [button("img/icons/tickCircle.svg", "[ACCEPT]", "accept"), button(...SWITCH)] }, node("div", {}, "text"));
        }
    }
    class GameOver {
        render() {
            return node("div", {}, node("Panel", {}, node("div", {}, button(...SWITCH), button(undefined, "[RETRY]", "retry"), button("/img/icons/quit.svg", "[EXIT]", "exit"))));
        }
    }
    w.classes = { Target, GameOver };
    w.stock = { Target: Target.prototype.render, GameOver: GameOver.prototype.render };
    const load = (id, ...deps) => {
        let out;
        vm.runInNewContext(read(id), { define: (_d, f) => { out = f(...deps); }, Promise });
        return out;
    };
    w.module = load("keepteam", load("native"), load("teams"));
    w.std = {
        h: node,
        log: { warn: (...a) => w.warned.push(a) },
        screen: { view },
        game: {
            require: (id) => Promise.resolve(
                id.endsWith("FanfareNewSeasonTarget") ? { _FanfareNewSeasonObjectives: Target }
                    : id.endsWith("GameOverScreen") ? { _GameOverScreen: GameOver }
                        : id.endsWith("LocalisationUtil") ? { teamName: (t) => "[TEAM_" + t + "]" }
                            : { translate: (k) => ({ "[TEAM_1]": "Ferrari", "[TEAM_8]": "RB" })[k] || k }),
        },
    };
    w.store = {
        get: () => w.state,
        watch: (select, fn) => {
            const it = { select, fn };
            w.watchers.push(it);
            return () => { w.watchers = w.watchers.filter((x) => x !== it); };
        },
    };
    w.set = (state) => { w.state = state; w.watchers.slice().forEach((x) => x.fn(x.select(state))); };
    w.draw = () => {
        const [accept, target] = new Target().render({}, {}).attributes.buttons;
        const over = new GameOver().render({}, {}).children[0].children[0].children;
        return { accept, target, over: over[0], rest: over.slice(1) };
    };
    return w;
}

const room = (team, more) => ({
    room: { code: "ABC", user: "a", team_names: { 8: "AlphaTauri" }, members: [] },
    live: { me: "a", members: [{ id: "h", name: "Hana", host: true, team: 2 }, { id: "a", name: "Ana", team, spectator: team === null }] },
    link: { state: "up" },
    ...more,
});
const isStock = (w) => {
    const d = w.draw();
    for (const b of [d.target, d.over])
        assert.deepEqual([b.attributes.icon, b.attributes.label, b.attributes.onSelect, b.attributes.disabled], [...SWITCH, undefined]);
};
const isBlocked = (w, why) => {
    const d = w.draw();
    for (const b of [d.target, d.over]) {
        assert.equal(b.attributes.disabled, true);
        assert.equal(b.attributes.label, "[STRING_LITERAL:Value=|" + why + "|]");
        assert.equal(b.attributes.icon, "img/icons/lock.svg");
    }
    assert.equal(d.accept.attributes.disabled, undefined);
    assert.deepEqual(d.rest.map((b) => b.attributes.disabled), [undefined, undefined], "retry and exit stay");
};
async function mounted(state) {
    const w = world();
    w.state = state;
    w.stop = w.module.mount(w.std, w.store);
    await settle();
    return w;
}

test("in a room both switch team buttons are off and say why", async () => {
    isBlocked(await mounted(room(1)), "You keep Ferrari in this room");
    isBlocked(await mounted(room(8)), "You keep RB in this room");
});

test("outside a room they are the game's own", async () => {
    isStock(await mounted(null));
    isStock(await mounted({ room: null, live: null, link: null }));
    isStock(await mounted(room(1, { live: null })));
    isStock(await mounted(room(1, { link: { state: "closed" } })));
});

test("after leaving the room, or when it closes, they are back", async () => {
    for (const after of [{ room: null, live: null, link: null }, room(1, { link: { state: "closed" } })]) {
        const w = await mounted(room(1));
        isBlocked(w, "You keep Ferrari in this room");
        w.set(after);
        isStock(w);
    }
    const w = await mounted(room(1));
    w.stop();
    isStock(w);
    assert.equal(w.classes.Target.prototype.render, w.stock.Target);
    assert.equal(w.classes.GameOver.prototype.render, w.stock.GameOver);
    assert.equal(w.watchers.length, 0);
});

test("a lost link or a missing live list does not open the switch, another room without a career does", async () => {
    const w = await mounted(room(1));
    w.set(room(1, { link: { state: "down" } }));
    isBlocked(w, "You keep Ferrari in this room");
    w.set(room(1, { live: null }));
    isBlocked(w, "You keep Ferrari in this room");
    const other = room(1, { live: null });
    w.set({ ...other, room: { ...other.room, code: "XYZ" } });
    isStock(w);
});

test("a room that starts to play turns them off, and a spectator can't switch either", async () => {
    const w = await mounted(room(1, { live: null }));
    w.set(room(null));
    isBlocked(w, "Teams stay as they are in this room");
});

test("nothing is touched outside the career, and a game version without these screens is left alone", async () => {
    const front = world("Frontend");
    front.state = room(1);
    front.module.mount(front.std, front.store)();
    assert.equal(front.watchers.length, 0);
    isStock(front);
    const w = world();
    w.state = room(1);
    w.std.game.require = () => Promise.resolve({});
    const stop = w.module.mount(w.std, w.store);
    await settle();
    isStock(w);
    stop();
});

test("in the room's frame it runs alone, has its own switch and goes with the room", async () => {
    const w = world();
    w.state = room(1);
    let Frame;
    vm.runInNewContext(read("index"), { define: (_d, f) => { Frame = f(); }, Promise, WeakMap, setTimeout, clearTimeout });
    let off = "";
    const log = [];
    const frame = Frame.create({
        std: w.std, store: w.store, act: {}, shared: [], places: {}, joins: [],
        modules: [{ id: "keepteam", css: false }],
        load: (_id, ok) => ok(w.module), log: (line) => log.push(line), off: () => off,
    });
    frame.sync(true);
    await settle();
    isBlocked(w, "You keep Ferrari in this room");
    off = "hub keepteam";
    frame.sync();
    isStock(w);
    off = "hub";
    frame.sync();
    await settle();
    isBlocked(w, "You keep Ferrari in this room");
    frame.sync(false);
    isStock(w);
    assert.deepEqual(log, []);
});
