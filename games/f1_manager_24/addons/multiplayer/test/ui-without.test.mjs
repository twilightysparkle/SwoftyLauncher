import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";
import { createStage } from "./ui-rules-stage.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const mp = path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer/mp");
const NAMES = { Cancel: "UI_Cancel", Select: "UI_Select", Thumb_Right_Press: "R3" };
const BOX = "project/modules/dialogsModule/components/HorizontalDialogBox";

async function world({ room = "paused-player", screen, change, answer = { ok: true }, box = true } = {}) {
    const doc = JSON.parse(fs.readFileSync(path.join(here, "rooms", room + ".json"), "utf8"));
    if (change)
        change(doc.doc.live);
    const stage = createStage({ room: doc, screen });
    const made = {};
    const load = (n) => {
        if (n in made)
            return made[n];
        let out = null;
        stage.context.define = (deps, f) => { out = f(...deps.map((d) => load(d.replace("./", "")))); };
        vm.runInContext(fs.readFileSync(path.join(mp, n + ".js"), "utf8"), stage.context, { filename: n });
        return (made[n] = out);
    };
    stage.useStore(load("store"));
    const blockers = new Set();
    // The game's message box and button, as far as they are used here.
    const h = stage.std.h;
    const plain = (label) => String(label).replace(/^\[STRING_LITERAL:Value=\|(.*)\|\]$/, "$1");
    class Button extends stage.preact.Component { render(p) { return h("div", { className: "test-button", onClick: p.disabled ? undefined : p.onSelect }, plain(p.label)); } }
    class Box extends stage.preact.Component {
        render(p) {
            return p.showDialog ? h("div", { className: "test-box" }, h("div", null, p.title), h("div", null, p.description),
                p.defaultButtons.map((b) => h("div", { className: "test-answer", onClick: b.onSelect }, plain(b.label)))) : h("div", null);
        }
    }
    const parts = {
        "common/core/Input": { onShouldBlockInput: { add: (f) => blockers.add(f), remove: (f) => blockers.delete(f) } }, "common/core/InputTypes": { InputName: NAMES },
        "common/components/SimpleButton": { SimpleButton: Button }, "project/components/SimpleButton": { SimpleButton: Button },
        [BOX]: box ? { ModalHorizontalDialogBox: Box } : null,
    };
    const game = Object.assign({}, stage.std.game, { require: (n) => Promise.resolve(parts[n] || null) });
    const sent = [];
    const act = Object.assign({}, stage.act, { advance: (a) => { sent.push(JSON.parse(JSON.stringify(a))); return Promise.resolve(answer); } });
    const before = stage.left();
    const undo = load("without").mount(Object.create(stage.std, { game: { value: game } }), stage.store, act);
    const all = (cls, n = stage.document.body, out = []) => {
        if (n.nodeType === 1 && (" " + n.className + " ").includes(" " + cls + " "))
            out.push(n);
        (n.childNodes || []).forEach((c) => all(cls, c, out));
        return out;
    };
    return {
        stage, sent, undo, before, blockers, module: load("without"),
        button: () => all("test-button").concat(all("mp-button")).map((b) => plain(b.textContent)).join(" "),
        box: () => all("test-box").map((b) => b.textContent).join(" "),
        async open() { all("test-button").concat(all("mp-button"))[0].click(); await stage.run(50); },
        async answer(n) { all("test-answer")[n].click(); await stage.run(50); },
        async press(name) {
            const took = [true, false].map((down) => [...blockers].map((f) => f({ inputName: name, button: { isPressed: () => down } })).some(Boolean));
            await stage.run(50);
            return took;
        },
    };
}

for (const screen of ["hub", "other"])
    test("the host can go on without a paused player on the screen " + screen + ", after a second yes", async () => {
        const w = await world({ screen });
        await w.stage.run(3000);
        assert.equal(w.button(), "", "the connection line comes first");
        await w.stage.run(2000);
        assert.equal(w.button(), "Go on without Sky");
        assert.equal(w.box(), "");
        await w.open();
        assert.match(w.box(), /Go on without Sky\?.*misses everything until their game works again/);
        assert.deepEqual(w.sent, []);
        await w.answer(1);
        assert.deepEqual([w.box(), w.sent.length], ["", 0]);
        await w.open();
        await w.answer(0);
        assert.deepEqual([w.box(), w.sent], ["", [{ without: ["u-sky"] }]]);
        w.undo();
        await w.stage.run(1000);
        assert.deepEqual(w.stage.left(), w.before);
    });

test("the race view never has the button, the question or its key, whoever the room waits for", async () => {
    for (const room of fs.readdirSync(path.join(here, "rooms")).map((f) => f.replace(".json", ""))) {
        const w = await world({ room, screen: "weekend" });
        await w.stage.run(6000);
        assert.deepEqual([w.button(), w.box(), await w.press("R3")], ["", "", [false, false]], room);
    }
    const w = await world({ screen: "other" });
    await w.stage.run(5000);
    await w.open();
    w.stage.go("weekend");
    await w.stage.run(300);
    assert.deepEqual([w.button(), w.box()], ["", ""], "a question that is open closes when the race view comes");
    w.stage.go("other");
    await w.stage.run(300);
    assert.deepEqual([w.button(), w.box()], ["Go on without Sky", ""], "and doesn't come back by itself");
});

test("a controller opens the question, and the game doesn't get that press", async () => {
    const w = await world();
    await w.stage.run(5000);
    assert.deepEqual(await w.press("UI_Select"), [false, false]);
    assert.deepEqual(await w.press("R3"), [true, true]);
    assert.notEqual(w.box(), "");
    assert.deepEqual(await w.press("UI_Select"), [false, false], "the message box answers to its own buttons");
    w.undo();
    assert.equal(w.blockers.size, 0);
});

test("the chat covers the page, so the button waits until it is closed", async () => {
    const w = await world({ screen: "hub" });
    await w.stage.run(5000);
    const panel = w.stage.document.createElement("div");
    panel.className = "mp-chat-panel";
    w.stage.document.body.appendChild(panel);
    await w.stage.run(300);
    assert.deepEqual([w.button(), await w.press("R3")], ["", [false, false]]);
    w.stage.document.body.removeChild(panel);
    await w.stage.run(300);
    assert.equal(w.button(), "Go on without Sky");
});

test("without the game's message box there is no button", async () => {
    const w = await world({ box: false });
    await w.stage.run(6000);
    assert.equal(w.button(), "");
    assert.deepEqual(await w.press("R3"), [false, false]);
});

test("a question nobody answers closes by itself, and all goes when the player is back", async () => {
    const w = await world();
    await w.stage.run(5000);
    await w.open();
    await w.stage.run(21000);
    assert.deepEqual([w.box(), w.button(), w.sent.length], ["", "Go on without Sky", 0]);
    await w.open();
    const back = JSON.parse(fs.readFileSync(path.join(here, "rooms", "paused-player.json"), "utf8"));
    back.doc.live.paused = null;
    if (back.doc.live.day)
        back.doc.live.day.can_advance_without = false;
    w.stage.set(back);
    await w.stage.run(1000);
    assert.deepEqual([w.box(), w.button()], ["", ""]);
});

test("a refusal is said in the button", async () => {
    const w = await world({ answer: { ok: false, reason: "Sky is back already." } });
    await w.stage.run(5000);
    await w.open();
    await w.answer(0);
    assert.equal(w.button(), "Sky is back already.");
    await w.stage.run(9000);
    assert.equal(w.button(), "Go on without Sky");
});

test("who the host can go on without", async () => {
    const { model } = (await world()).module;
    const live = (more) => ({ live: Object.assign({ me: "h", members: [
        { id: "h", name: "Ari", host: true, connected: true, ready: true }, { id: "b", name: "Jo", connected: true },
        { id: "c", name: "Kim", connected: false }, { id: "s", name: "Eve", connected: true, spectator: true }] }, more) });
    const who = (more) => { const w = model.waitsFor(live(more)); return w ? [w.why, w.ids.join()] : null; };
    const day = (more) => ({ day: Object.assign({ waiting_for: ["b", "c", "s"], can_advance_without: true, advancing: false }, more) });
    assert.deepEqual(who(day()), ["day", "b,c"]);
    assert.equal(who(day({ can_advance_without: false })), null, "the room doesn't allow it yet");
    assert.equal(who(day({ advancing: true })), null);
    assert.deepEqual(who(Object.assign(day(), { paused: { member: "c" } })), ["paused", "c"], "a pause comes before the day");
    assert.equal(who(day({ waiting_for: ["h", "b"] })), null, "the host isn't ready either");
    assert.equal(who(Object.assign(day({ waiting_for: ["h", "c"] }), { paused: { member: "c" } })), null);
    assert.equal(who({ paused: { member: "c" } }), null, "no day waits");
    for (const race of [{ in_session: true, session: "Practice 1" }, { in_session: false }])
        for (const paused of [null, { member: "c" }])
            assert.equal(who(Object.assign(day(), { race, paused })), null, "a race weekend waits for nobody but at a session start");
    assert.equal(who(Object.assign(day(), { paused: { member: "h" } })), null, "not without the host's own game");
    assert.deepEqual(who({ paused: { member: "c" }, race: { gate: { can_start_without: ["b"] } } }), ["start", "b,c"], "one answer for the start and the pause");
    assert.equal(who({ paused: { member: "c" }, race: { gate: { can_start_without: [] } } }), null);
    assert.equal(who(Object.assign(day(), { me: "b" })), null, "guests can't");
    assert.equal(who(Object.assign(day(), { host_left: true })), null);
    assert.equal(who(Object.assign(day(), { not_live: "why" })), null);
    const say = (more) => model.wording(model.waitsFor(live(more)));
    assert.equal(say(day()).label, "Go on without 2 players");
    assert.match(say(day()).text, /^Jo and Kim aren't ready yet\./);
    assert.match(say(day({ waiting_for: ["c"] })).text, /^Kim is away\./);
    assert.match(say(day()).text, /The day moves on without them\. What they changed since the last day isn't included\.$/);
    assert.equal(say({ race: { gate: { can_start_without: ["b"] } } }).label, "Start without Jo");
    assert.equal(say({ race: { gate: { can_start_without: ["b"], why: "Jo's car is missing a part" } } }).text, "Jo's car is missing a part. The session starts without them.");
    const parts = [{ member: "b", car: 1, part: "FrontWing", why: "destroyed" }, { member: "b", car: 2, part: "FrontWing", why: "destroyed" }];
    const start = (without, more) => ({ race: { gate: { can_start_without: without, parts: parts.concat(more || []), why: "Jo's car has a destroyed part" } } });
    assert.match(say(start(["b"])).text, /^Jo's car has a destroyed part\. The/);
    assert.match(say(start(["c"])).text, /^Kim is away\./, "another player's parts are not the reason");
    assert.equal(who(start(["b"], [{ member: "h", car: 1, part: "FrontWing", why: "missing" }])), null, "the host's own car holds the start too");
});

test("no button in a running practice while the room still lists who the next day waits for", async () => {
    const w = await world({ room: "practice", screen: "weekend", change: (live) => {
        live.day.waiting_for = live.members.filter((m) => !m.spectator).map((m) => m.id);
        live.day.can_advance_without = true;
        live.members.forEach((m) => { m.ready = false; });
    } });
    await w.stage.run(40000);
    assert.equal(w.button(), "");
    assert.deepEqual(await w.press("R3"), [false, false], "the game keeps the stick");
});
