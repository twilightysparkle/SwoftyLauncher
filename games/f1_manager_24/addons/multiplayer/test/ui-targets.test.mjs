import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";
import { focusable, nativeModule } from "./native-module.mjs";
import { Words } from "./words-module.mjs";

const mp = path.join(path.dirname(fileURLToPath(import.meta.url)), "../ui/swofty/addons/swofty.f1m-multiplayer/mp");
const plain = (x) => JSON.parse(JSON.stringify(x));
const settle = () => new Promise((r) => setTimeout(r, 5));
const h = (nodeName, attributes, ...children) => ({ nodeName, attributes: attributes || {}, children: children.flat(9) });
const Kit = { h, cls: (...a) => a.filter(Boolean).join(" "), use: () => () => {}, model: { gameText: (t) => t } };

function world() {
    const Native = nativeModule();
    const load = (file, ...deps) => {
        let made = null;
        vm.runInNewContext(fs.readFileSync(path.join(mp, file), "utf8"), { define: (_d, f) => { made = f(...deps); }, Promise, Date, setTimeout, clearTimeout });
        return made;
    };
    const Days = load("days.js", Kit, {}, Native, Words);
    return { Days, Targets: load("targets.js", Kit, Native, Words, Days) };
}

function room(me, ready = [], day = {}, live = {}) {
    const members = [{ id: "a", name: "Ari", team: 1, host: true, connected: true }, { id: "b", name: "Bea", team: 2, connected: true }].map((m) => ({ ...m, ready: ready.includes(m.id) }));
    return { room: { code: "ABC" }, link: { state: "live" }, live: { me, members, race: null, host_left: false, notices: [],
        day: { date: "2026-03-01", advancing: false, waiting_for: ["a", "b"].filter((id) => !ready.includes(id)), ...day }, ...live } };
}

const { Days, Targets } = world();
const say = (s, more) => { const d = Targets.model.decide({ view: Days.model.select(s), advance: 41, pending: null, said: null, now: 0, ...more }); return d && [d.label, d.sub, d.press]; };

test("the last button of the race targets counts who has confirmed and says who is missing", () => {
    for (const me of ["a", "b"])
        assert.deepEqual(say(room(me)), ["Confirm, 0 of 2", "To the race weekend", "game"]);
    assert.deepEqual(say(room("a", ["b"])), ["Confirm, 1 of 2", "Everyone else is ready", "game"]);
    assert.deepEqual(say(room("a", ["a"])), ["Confirmed, 1 of 2", "Waiting for Bea", "unready"]);
    assert.deepEqual(say(room("b", ["a", "b"], { entering: { id: 1, step: "merging", waiting_for: [], go: false } })), ["Everyone is ready", "Putting the careers together", "none"]);
    assert.deepEqual(say(room("b", [], {}, { host_left: true })), ["Waiting for Ari", "Not connected", "none"]);
});

test("the other buttons of the page, and every button without company, are the game's own", () => {
    for (const advance of [39, 40, 42, 3])
        assert.equal(say(room("a"), { advance }), null);
    const alone = room("a");
    alone.live.members.pop();
    assert.equal(say(alone), null);
    assert.equal(say(null), null);
    assert.equal(say({ ...room("a"), link: { state: "closed" } }), null);
});

async function mounted(first, chosen = { 1: 0, 2: 1 }) {
    const w = world();
    const sent = [];
    const pressed = [];
    let watch = null;
    let core = null;
    class Continue { constructor(props) { this.props = props; } onSelect() { this.props.onSelect(); } render(props) { return props; } forceUpdate() {} }
    class Page { constructor() { this.base = {}; } onContinue(a) { pressed.push(a); } render() { return h("div"); } forceUpdate() {} }
    const std = {
        h, screen: { view: "TeamManagement" }, log: { warn: (...a) => assert.fail(a.join(" ")), error: (...a) => assert.fail(a.join(" ")) },
        flow: { onContinue: (f) => { core = f; return { remove() { core = null; } }; } },
        game: { require: async (id) => (/ContinueButton$/.test(id) ? { _ContinueButton: Continue } : /DataStore$/.test(id) ? { getValue: (p, k) => (k === "nextRaceID" ? 9 : k === "difficulty" ? chosen[p[2]] : null) }
            : { SponsorTargetsPreRaceDriver: focusable(Page, h) }) },
    };
    const store = { get: () => first, watch: (pick, f) => { watch = (s) => f(pick(s)); return () => { watch = null; }; } };
    const stop = w.Targets.mount(std, store, { ready: (a) => { sent.push(plain(a)); return Promise.resolve({ ok: true }); } });
    await settle();
    const page = new Page();
    page.render({}, {});
    const button = new Continue({ advanceType: 41, label: "Confirm", subLabel: "Session Preparation", onSelect: () => { pressed.push("stock"); core(); } });
    return { button, pressed, sent, stop, set: (s) => watch(s), label: () => { const p = button.render(button.props, {}); return [p.label, p.subLabel, p.disabled]; } };
}

test("the confirm is the game's own press and shows at once; a second one takes it back", async () => {
    const t = await mounted(room("a"));
    assert.deepEqual(t.label(), ["Confirm, 0 of 2", "To the race weekend", undefined]);
    t.button.onSelect();
    assert.deepEqual([t.label()[0], t.pressed, t.sent], ["Confirmed, 1 of 2", ["stock"], []]);
    t.set(room("a", ["a"]));
    t.button.onSelect();
    await settle();
    assert.deepEqual([t.label()[0], t.pressed, t.sent], ["Confirm, 0 of 2", ["stock"], [{ ready: false }]]);
    t.set(room("a", ["a", "b"], { entering: { id: 1, step: "merging", waiting_for: [], go: false } }));
    assert.equal(t.label()[2], true);
    t.button.onSelect();
    assert.equal(t.pressed.length, 1, "no press while the room goes in");
    t.stop();
    assert.deepEqual(t.label(), ["Confirm", "Session Preparation", undefined]);
});

test("targets that are asked for again are confirmed for the player once, and only when both cars have theirs", async () => {
    const go = (id) => room("b", [], { entering: { id, step: "you", waiting_for: [], go: true } });
    const t = await mounted(room("b"));
    t.set(go(1));
    t.set(go(1));
    assert.deepEqual(t.pressed, [41]);
    t.stop();
    const missing = await mounted(room("b"), { 1: 0, 2: -1 });
    missing.set(go(1));
    assert.deepEqual(missing.pressed, []);
    missing.stop();
});
