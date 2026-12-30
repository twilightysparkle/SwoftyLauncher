import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";
import { createStage } from "./ui-rules-stage.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const mp = path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer/mp");
const NAMES = { Facebutton_Top: "Y", Select: "UI_Select" };
const T0 = 1800000000000;
const MEMBERS = [
    { id: "h", name: "Swofty", host: true, connected: true }, { id: "a", name: "ASHTON", connected: true },
    { id: "b", name: "Kim", connected: true }, { id: "c", name: "Jo", connected: true }, { id: "s", name: "Eve", connected: true, spectator: true },
];
const plain = (label) => String(label).replace(/^\[STRING_LITERAL:Value=\|(.*)\|\]$/, "$1");

async function world({ me = "a", race = {}, live = {}, answer = { ok: true }, paused = false } = {}) {
    const doc = JSON.parse(fs.readFileSync(path.join(here, "rooms", "practice.json"), "utf8"));
    Object.assign(doc.doc.live, { me, members: MEMBERS, not_live: null, paused: null, host_left: false }, live);
    doc.doc.live.race = Object.assign({ session: "Practice 1", rate: 1, asks: [], my_ask: null, rate_by: null, gate: null }, race);
    doc.now = T0 / 1000;
    const stage = createStage({ room: doc, screen: "weekend" });
    stage.document.getElementsByTagName = () => stage.document.documentElement.all();
    const waits = { late: false, went: 0 };
    const made = { pause: { late: () => waits.late, goOn: async () => { waits.went++; return answer; } } };
    const load = (n) => {
        if (n in made)
            return made[n];
        let out = null;
        stage.context.define = (deps, f) => { out = f(...deps.map((d) => load(d.replace("./", "")))); };
        vm.runInContext(fs.readFileSync(path.join(mp, n + ".js"), "utf8"), stage.context, { filename: n });
        return (made[n] = out);
    };
    stage.useStore(load("store"));
    const h = stage.std.h;
    const { Component } = stage.preact;
    const blockers = new Set();
    const engine = [];
    // The game's speed control as far as it matters here: it draws the speed it is given, a press asks for the next one,
    // and the panel sends that to the engine.
    const events = { SetPlaybackRate: (v) => { engine.push(v); } };
    const stock = events.SetPlaybackRate;
    class GameSpeedStepper extends Component {
        componentDidMount() { this.base._component = this; }
        enqueueForceUpdate() { this.forceUpdate(); }
        render(p) {
            const go = (by) => () => { if (!p.disabled) p.onChange((p.listIndex + by + 5) % 5); };
            return h("div", { className: "stepper" + (p.disabled ? " off" : "") }, h("div", { className: "less", onClick: go(-1) }), h("div", { className: "value" }, [1, 2, 4, 8, 16][p.listIndex] + "x"), h("div", { className: "more", onClick: go(1) }));
        }
    }
    class ControlPanel extends Component {
        componentDidMount() { this.base._component = this; }
        enqueueForceUpdate() { this.forceUpdate(); }
        render(p) {
            return h("div", { className: "panel" }, h(GameSpeedStepper, { listIndex: 0, disabled: false, onChange: (i) => events.SetPlaybackRate([1, 2, 4, 8, 16][i]) }));
        }
    }
    class SimpleButton extends Component { render(p) { return h("div", { className: "test-button", onClick: p.disabled ? undefined : p.onSelect }, plain(p.label)); } }
    class Icon extends Component { render(p) { return h("div", { className: "test-icon" }, p.inputName); } }
    const parts = {
        "project/modules/raceWeekend/controlPanel/ControlPanel": { ControlPanel }, "project/modules/raceWeekend/controlPanel/RaceStepper": { GameSpeedStepper },
        "project/modules/raceWeekend/RaceWeekendEvents": events, "project/components/SimpleButton": { SimpleButton },
        "common/core/Input": { onShouldBlockInput: { add: (f) => blockers.add(f), remove: (f) => blockers.delete(f) } }, "common/core/InputTypes": { InputName: NAMES },
        "common/components/InputIcon": { ControllerExclusiveInputIcon: Icon },
    };
    const std = Object.create(stage.std, { log: { value: Object.assign({}, stage.std.log, { warn: (...a) => { throw new Error(a.join(" ")); } }) }, game: { value: Object.assign({}, stage.std.game, { require: (n) => Promise.resolve(parts[n] || null) }) } });
    const sent = [];
    const act = Object.assign({}, stage.act, { rate: (a) => { sent.push(a.rate); return Promise.resolve(answer); } });
    const box = stage.document.createElement("div");
    stage.document.body.appendChild(box);
    let panel = { hideUI: false, modifiers: "", paused };
    let dom = stage.preact.render(h(ControlPanel, panel), box);
    const before = stage.left();
    const undo = load("speed").mount(std, stage.store, act);
    await stage.run(50);
    const all = (cls, n = stage.document.body, out = []) => {
        if (n.nodeType === 1 && (" " + n.className + " ").includes(" " + cls + " "))
            out.push(n);
        (n.childNodes || []).forEach((c) => all(cls, c, out));
        return out;
    };
    const texts = (cls) => all(cls).map((x) => x.textContent);
    return {
        waits, stage, sent, engine, events, stock, undo, before, blockers, model: load("speed").model,
        speed: () => texts("value")[0], off: () => all("off").length > 0,
        line: () => texts("ControlPanel_hideUILabel").join(" | "), offers: () => texts("test-button"), icons: () => texts("test-icon"),
        async up(n = 1) { for (let i = 0; i < n; i++) { all("more")[0].click(); await stage.run(100); } },
        async down() { all("less")[0].click(); await stage.run(100); },
        async take(i) { all("test-button")[i].click(); await stage.run(50); },
        async press(name) {
            const took = [true, false].map((down) => [...blockers].map((f) => f({ inputName: name, button: { isPressed: () => down } })).some(Boolean));
            await stage.run(50);
            return took;
        },
        async room(change) { Object.assign(doc.doc.live.race, change); stage.set(JSON.parse(JSON.stringify(doc))); await stage.run(50); },
        async live(change) { Object.assign(doc.doc.live, change); stage.set(JSON.parse(JSON.stringify(doc))); await stage.run(50); },
        async draw(props) { panel = Object.assign({}, panel, props); dom = stage.preact.render(h(ControlPanel, panel), box, dom); await stage.run(50); },
    };
}

test("a guest's control shows the room's speed, and presses on the way to a speed are one suggestion", async () => {
    const w = await world();
    assert.equal(w.speed(), "1x");
    assert.equal(w.line(), "");
    await w.up(3);
    assert.deepEqual([w.speed(), w.line(), w.sent], ["1x", "Suggest 8x to Swofty", []]);
    await w.stage.run(1000);
    assert.deepEqual([w.speed(), w.line(), w.sent], ["1x", "Suggested 8x to Swofty, waiting", [8]]);
    await w.up();
    await w.stage.run(1000);
    assert.deepEqual([w.speed(), w.line(), w.sent], ["1x", "Suggested 16x to Swofty, waiting", [8, 16]]);
    assert.deepEqual(w.engine, [], "the guest's own game never changes its speed");
});

test("the host's way past a player whose screen is open for long stands first, and goes with it", async () => {
    const asks = [{ member: "a", rate: 4, at: T0 }, { member: "b", rate: 8, at: T0 }, { member: "c", rate: 2, at: T0 }];
    const w = await world({ me: "h", race: { asks } });
    assert.equal(w.offers().includes("Go on without waiting"), false);
    w.waits.late = true;
    await w.stage.run(600);
    assert.equal(w.offers()[0], "Go on without waiting");
    assert.equal(w.offers().length, 3);
    await w.press("Y");
    assert.deepEqual([w.waits.went, w.sent], [1, []]);
    await w.draw({ showHideUIToggle: false });
    assert.deepEqual(w.offers(), ["Go on without waiting"]);
    await w.take(0);
    assert.equal(w.waits.went, 2);
    w.waits.late = false;
    await w.stage.run(600);
    assert.equal(w.offers().includes("Go on without waiting"), false);
    const guest = await world({ me: "a" });
    guest.waits.late = true;
    await guest.stage.run(600);
    assert.deepEqual(guest.offers(), []);
});

test("the game's control goes round, and going back to the room's speed takes a suggestion back", async () => {
    const w = await world({ race: { rate: 2 } });
    await w.down();
    await w.down();
    assert.equal(w.line(), "Suggest 16x to Swofty");
    await w.stage.run(1000);
    await w.up();
    await w.up();
    assert.equal(w.line(), "");
    await w.stage.run(1000);
    assert.deepEqual([w.line(), w.sent], ["", [16, 2]]);
    await w.up();
    await w.down();
    await w.stage.run(1000);
    assert.deepEqual(w.sent, [16, 2], "nothing was suggested, so there is nothing to take back");
});

test("a guest reads that the suggestion was taken", async () => {
    const w = await world();
    await w.up(2);
    await w.stage.run(1000);
    await w.room({ rate: 4 });
    assert.deepEqual([w.speed(), w.line()], ["4x", "Swofty took your 4x"]);
    await w.room({ rate_by: { member: "h", asked_by: "a", at: T0 + 2000 } });
    assert.equal(w.line(), "Swofty took your 4x");
    await w.stage.run(7000);
    assert.equal(w.line(), "");
});

test("a guest reads that the suggestion was not taken", async () => {
    const w = await world();
    await w.up(2);
    await w.stage.run(24000);
    assert.deepEqual([w.speed(), w.line()], ["1x", "Swofty didn't take your 4x"]);
    await w.stage.run(7000);
    assert.equal(w.line(), "");
    await w.up(2);
    await w.stage.run(1000);
    await w.room({ rate: 2 });
    assert.equal(w.line(), "Swofty chose 2x, not your 4x");
    await w.stage.run(30000);
    assert.equal(w.line(), "", "the answer is said once");
});

test("a suggestion the room refuses says why", async () => {
    const w = await world({ answer: { ok: false, reason: "The room is closed." } });
    await w.up();
    await w.stage.run(1000);
    assert.equal(w.line(), "The room is closed.");
    await w.stage.run(30000);
    assert.equal(w.line(), "");
});

test("everyone reads who changed the speed, also when the room says later who suggested it", async () => {
    for (const me of ["b", "s"]) {
        const w = await world({ me, race: { rate_by: { member: "h", asked_by: "c", at: T0 - 5000 } } });
        assert.equal(w.line(), "", "nothing about a change from before");
        await w.room({ rate: 4 });
        assert.deepEqual([w.speed(), w.line()], ["4x", "Swofty set the speed to 4x"]);
        await w.room({ rate_by: { member: "h", asked_by: "a", at: T0 + 100 } });
        assert.equal(w.line(), "Swofty took ASHTON's 4x");
    }
});

test("a controller's press is taken under the tutorial's empty layer, not under one that speaks", async () => {
    for (const [shows, took] of [[[], true], [["TutorialComms_root"], false]]) {
        const w = await world({ me: "h" });
        await w.room({ asks: [{ member: "a", rate: 4, at: T0 }] });
        const { document } = w.stage;
        const box = document.createElement("div");
        box.className = "LayerCollection";
        const layer = document.createElement("div");
        layer.setAttribute("layerPriority", "9");
        shows.forEach((name) => { const it = document.createElement("div"); it.className = name; layer.appendChild(it); });
        box.appendChild(layer);
        document.body.appendChild(box);
        assert.deepEqual(await w.press("Y"), [took, took], "tutorial layer showing " + shows);
    }
});

test("the host gets a suggestion as a button at the control and takes it with one press", async () => {
    const w = await world({ me: "h" });
    assert.deepEqual(w.offers(), []);
    await w.room({ asks: [{ member: "a", rate: 4, at: T0 }] });
    assert.deepEqual(w.offers(), ["ASHTON suggests 4x"]);
    await w.take(0);
    assert.deepEqual(w.sent, [4]);
    await w.room({ rate: 4, asks: [], rate_by: { member: "h", asked_by: "a", at: T0 + 500 } });
    assert.deepEqual([w.offers(), w.line()], [[], "You took ASHTON's 4x"]);
});

test("a controller takes the most wanted suggestion, and the game keeps every other press", async () => {
    const w = await world({ me: "h", race: { asks: [{ member: "a", rate: 4, at: T0 }, { member: "b", rate: 8, at: T0 - 9000 }, { member: "c", rate: 8, at: T0 - 9000 }] } });
    assert.deepEqual(w.offers(), ["Kim and Jo suggest 8x", "ASHTON suggests 4x"]);
    assert.deepEqual(w.icons(), ["Y"], "one button says which one it takes");
    assert.deepEqual(await w.press("UI_Select"), [false, false]);
    assert.deepEqual(await w.press("Y"), [true, true]);
    assert.deepEqual(w.sent, [8]);
});

test("the button leaves the controller's key alone when it isn't on screen", async () => {
    const w = await world({ me: "h", race: { asks: [{ member: "a", rate: 4, at: T0 }] } });
    for (const props of [{ hideUI: true }, { hideUI: false, modifiers: "hidden" }]) {
        await w.draw(props);
        assert.deepEqual(w.offers(), []);
        assert.deepEqual(await w.press("Y"), [false, false]);
    }
    await w.draw({ modifiers: "" });
    const replay = w.stage.document.createElement("div");
    replay.className = "ReplayNotification_root show";
    w.stage.document.body.appendChild(replay);
    await w.stage.run(600);
    assert.deepEqual([w.offers().length, w.icons()], [1, []], "a mouse still takes it");
    assert.deepEqual(await w.press("Y"), [false, false], "the replay has that button");
    assert.deepEqual(w.sent, []);
});

test("a suggestion goes away by itself, and with the host's own change", async () => {
    const w = await world({ me: "h", race: { asks: [{ member: "a", rate: 4, at: T0 }] } });
    await w.stage.run(19000);
    assert.equal(w.offers().length, 1);
    await w.stage.run(2000);
    assert.deepEqual(w.offers(), []);
    await w.room({ asks: [{ member: "a", rate: 8, at: T0 + 21000 }] });
    assert.deepEqual(w.offers(), ["ASHTON suggests 8x"]);
    await w.room({ rate: 2, rate_by: { member: "h", asked_by: null, at: T0 + 22000 } });
    assert.deepEqual([w.offers(), w.line()], [[], ""], "the host needs no word about a press of their own");
    await w.room({ rate: 8, rate_by: { member: "h", asked_by: "a", at: T0 + 23000 } });
    assert.equal(w.line(), "", "the old suggestion was not on offer");
});

test("a refused change says why at the host's control", async () => {
    const w = await world({ me: "h", answer: { ok: false, reason: "The game is busy." }, race: { asks: [{ member: "a", rate: 4, at: T0 }] } });
    await w.take(0);
    assert.deepEqual([w.offers(), w.line()], [["ASHTON suggests 4x"], "The game is busy."], "the button stays for another try");
    await w.take(0);
    assert.deepEqual(w.sent, [4, 4]);
    await w.stage.run(7000);
    assert.equal(w.line(), "");
});

test("a pause changes nothing about suggesting and taking", async () => {
    const pause = { on: true, by: "h", at: T0 };
    const guest = await world({ race: { pause }, paused: true });
    await guest.up(2);
    await guest.stage.run(1000);
    assert.deepEqual([guest.line(), guest.sent], ["Suggested 4x to Swofty, waiting", [4]]);
    const host = await world({ me: "h", race: { pause, asks: [{ member: "a", rate: 4, at: T0 }] }, paused: true });
    await host.take(0);
    assert.deepEqual([host.sent, host.engine], [[4], []]);
});

test("the host's own control is the game's", async () => {
    const w = await world({ me: "h", race: { rate: 4 } });
    await w.up();
    assert.deepEqual([w.engine, w.sent, w.speed()], [[2], [], "1x"]);
    assert.equal(w.events.SetPlaybackRate(8), undefined);
    assert.deepEqual(w.engine, [2, 8]);
});

test("a guest's game asks for no speed by itself, and gets its own control back after the session", async () => {
    const w = await world();
    w.events.SetPlaybackRate(1);
    assert.deepEqual(w.engine, []);
    await w.room({ session: null });
    w.events.SetPlaybackRate(1);
    assert.deepEqual(w.engine, [1]);
    await w.up();
    assert.deepEqual([w.engine, w.sent], [[1, 2], []]);
});

test("a spectator, and a guest without a host, only see the speed", async () => {
    for (const it of [{ me: "s" }, { live: { host_left: true } }]) {
        const w = await world(Object.assign({ race: { rate: 8 } }, it));
        assert.deepEqual([w.speed(), w.off()], ["8x", true]);
        await w.up();
        await w.stage.run(1000);
        assert.deepEqual([w.sent, w.engine, w.line()], [[], [], ""]);
    }
});

test("a suggestion that was being chosen dies with the session", async () => {
    const w = await world();
    await w.up();
    await w.room({ session: "Qualifying" });
    await w.stage.run(2000);
    assert.deepEqual([w.line(), w.sent], ["", []]);
});

test("three and more players for one speed are counted", async () => {
    const { model } = await world();
    assert.equal(model.offerText({ rate: 4, names: ["A", "B", "C"] }), "3 players suggest 4x");
    assert.equal(model.step(4, 2, 3), 8);
    assert.equal(model.step(4, 0, 4), 2, "the last speed is the one before the first");
    assert.equal(model.step(4, 4, 4), 4, "a held arrow stops at the end");
    const asks = [{ member: "a", rate: 4, at: 5 }, { member: "gone", rate: 8, at: 5 }, { member: "b", rate: 3, at: 5 }];
    assert.equal(model.offersOf({ members: MEMBERS, race: { rate: 1, asks } }, 10).length, 1);
});

test("everything goes with the room", async () => {
    for (const me of ["h", "a"]) {
        const w = await world({ me, race: { asks: [{ member: "b", rate: 4, at: T0 }] } });
        if (me === "a")
            await w.up();
        w.undo();
        await w.stage.run(1000);
        assert.deepEqual(w.stage.left(), w.before);
        assert.equal(w.blockers.size, 0);
        assert.equal(w.events.SetPlaybackRate, w.stock);
        assert.deepEqual([w.offers(), w.line(), w.sent, w.speed()], [[], "", [], "1x"]);
        await w.up();
        assert.deepEqual(w.engine, [2]);
    }
});

test("no line is longer than the room between the driver panels", async () => {
    const { model } = await world();
    const long = [{ id: "a", name: "W".repeat(40), connected: true }, { id: "b", name: "M".repeat(40), connected: true }, { id: "c", name: "Jo", connected: true }];
    const asks = [{ member: "a", rate: 16, at: 5 }, { member: "b", rate: 16, at: 5 }, { member: "c", rate: 4, at: 5 }];
    const [first, second] = model.offersOf({ members: long, race: { rate: 1, asks } }, 10).map(model.offerText);
    assert.ok(first.length <= 50, first);
    assert.equal(second, "Jo suggests 4x");
    assert.match(fs.readFileSync(path.join(mp, "speed.css"), "utf8"), /\.f1m-speed-offers \{[^}]*flex-direction: column-reverse/, "one above the other, the most wanted next to the speed");
});
