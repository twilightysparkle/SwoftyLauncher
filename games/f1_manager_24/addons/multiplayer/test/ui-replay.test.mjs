import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";

const mp = path.join(path.dirname(fileURLToPath(import.meta.url)), "../ui/swofty/addons/swofty.f1m-multiplayer/mp");
const settle = async () => { for (let i = 0; i < 5; i++) await new Promise((r) => setImmediate(r)); };
const node = (nodeName, attributes, ...children) => ({ nodeName, attributes, children });
const has = (v, name) => String((v.attributes || {}).className || (v.attributes || {}).rootClassName || "").split(" ").includes(name);
const find = (v, name) => (v && v.nodeName ? (has(v, name) ? v : v.children.map((c) => find(c, name)).find(Boolean)) : undefined);

async function world(state, view = "RaceWeekend") {
    const load = (id, ...deps) => {
        let out;
        vm.runInNewContext(fs.readFileSync(path.join(mp, id + ".js"), "utf8"), { define: (_d, f) => { out = f(...deps); }, Promise });
        return out;
    };
    const w = { state, watched: [], played: 0, asked: [], warned: [] };
    // As the game draws it, as far as it matters here.
    w.Banner = class {
        onSelect() { w.played += 1; }
        render() {
            const press = () => this.onSelect();
            return node("div", { className: "ReplayNotification_root" },
                node("div", { className: "ReplayNotification_buttonBehaviour show", onClick: press, onMouseDown: press, onMouseEnter: press, onMouseLeave: press },
                    node("div", { className: "ReplayNotification_center" },
                        node("div", { className: "ReplayNotification_text" },
                            node("div", { className: "ReplayNotification_labelContainer" }, "Hill spun at turn 4"),
                            node("div", { className: "ReplayNotification_watchLabel" }, "Watch")),
                        node("div", { className: "ReplayNotification_inputContainer" },
                            node("div", { className: "ReplayNotification_progressBar left" }),
                            node("InputIcon", { rootClassName: "ReplayNotification_inputIcon" })))));
        }
    };
    const std = {
        h: node, screen: { view }, log: { warn: (...a) => w.warned.push(a) },
        game: { require: (id) => { w.asked.push(id); return Promise.resolve({ ReplayNotification: w.Banner }); } },
    };
    const store = { get: () => w.state, watch: (_s, f) => { w.watched.push(f); return () => { w.watched = w.watched.filter((x) => x !== f); }; } };
    w.undo = load("replay", load("native")).mount(std, store);
    await settle();
    w.draw = () => {
        const self = new w.Banner();
        return { self, tree: self.render({}, {}) };
    };
    return w;
}

const room = ({ host = false, race = { session: "Race" }, not_live } = {}) => ({ room: { code: "ABC" }, live: { me: "a", not_live, race, members: [{ id: "a", host }, { id: "b", host: !host }] } });

test("a guest's banner says what happened and offers no replay", async () => {
    const w = await world(room());
    const { self, tree } = w.draw();
    assert.equal(find(tree, "ReplayNotification_labelContainer").children[0], "Hill spun at turn 4");
    assert.ok(find(tree, "ReplayNotification_progressBar"));
    assert.equal(find(tree, "ReplayNotification_watchLabel"), undefined);
    assert.equal(find(tree, "ReplayNotification_inputIcon"), undefined);
    assert.deepEqual(Object.keys(find(tree, "ReplayNotification_buttonBehaviour").attributes), ["className"]);
    self.onSelect();
    assert.equal(w.played, 0);
    assert.deepEqual(w.warned, []);
});

test("the host, a race of one's own and a room that isn't live keep the replay", async () => {
    for (const state of [room({ host: true }), null, room({ race: null }), room({ not_live: true })]) {
        const w = await world(state);
        const { self, tree } = w.draw();
        assert.ok(find(tree, "ReplayNotification_watchLabel"));
        assert.equal(typeof find(tree, "ReplayNotification_buttonBehaviour").attributes.onClick, "function");
        self.onSelect();
        assert.equal(w.played, 1);
    }
});

test("a guest in a room that watches replays together has the button, and only there", async () => {
    const w = await world(room({ race: { session: "Race", replays: true } }));
    const { self, tree } = w.draw();
    assert.ok(find(tree, "ReplayNotification_watchLabel"));
    self.onSelect();
    assert.equal(w.played, 1);
    // A player with an older game joins.
    w.state = room({ race: { session: "Race", replays: false } });
    w.watched.forEach((f) => f(true));
    assert.equal(find(w.draw().tree, "ReplayNotification_watchLabel"), undefined);
});

test("a banner that is up when the room begins to watch together plays, also after more than one drawing", async () => {
    const w = await world(room({ race: { session: "Race", replays: false } }));
    const { self } = w.draw();
    self.render({}, {});
    self.onSelect();
    assert.equal(w.played, 0);
    w.state = room({ race: { session: "Race", replays: true } });
    assert.ok(find(self.render({}, {}), "ReplayNotification_watchLabel"));
    self.onSelect();
    assert.equal(w.played, 1);
});

test("the replay is back once the room is left or the part is taken out", async () => {
    const w = await world(room());
    w.state = null;
    w.watched.forEach((f) => f(false));
    assert.ok(find(w.draw().tree, "ReplayNotification_watchLabel"));
    w.state = room();
    assert.equal(find(w.draw().tree, "ReplayNotification_watchLabel"), undefined);
    w.undo();
    assert.ok(find(w.draw().tree, "ReplayNotification_watchLabel"));
    assert.equal(w.watched.length, 0);
});

test("other screens are left alone", async () => {
    assert.deepEqual((await world(room(), "TeamManagement")).asked, []);
});
