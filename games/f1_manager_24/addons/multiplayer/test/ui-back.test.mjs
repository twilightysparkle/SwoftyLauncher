import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";
import { createStage } from "./ui-rules-stage.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const mp = path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer/mp");
const BOX = "project/modules/dialogsModule/components/HorizontalDialogBox";
const older = { date: "2024-02-18", room_date: "2024-02-28", days: 10 };
const read = (name) => JSON.parse(fs.readFileSync(path.join(here, "rooms", name + ".json"), "utf8"));

async function world({ room = "days-working", host = true, live = { older }, answer = { ok: true }, without = false, asking = () => false } = {}) {
    const doc = read(room);
    const set = (more) => {
        const next = JSON.parse(JSON.stringify(doc));
        next.doc.live.members.forEach((m) => { m.host = (m.id === next.doc.live.me) === host; });
        next.doc.live.race = null;
        Object.assign(next.doc.live, more);
        return next;
    };
    const stage = createStage({ room: set(live), screen: "hub" });
    const made = { without: { isUp: () => without, isAsking: asking } };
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
        "common/core/Input": { onShouldBlockInput: { add: (f) => blockers.add(f), remove: (f) => blockers.delete(f) } }, "common/core/InputTypes": { InputName: { Thumb_Right_Press: "R3" } },
        "common/components/SimpleButton": { SimpleButton: Button }, "project/components/SimpleButton": { SimpleButton: Button }, [BOX]: { ModalHorizontalDialogBox: Box }, [BOX.replace("dialogsModule", "DialogsModule")]: { ModalHorizontalDialogBox: Box },
    };
    const game = Object.assign({}, stage.std.game, { require: (n) => Promise.resolve(parts[n] || null) });
    const sent = [];
    const before = stage.left();
    const act = Object.assign({}, stage.act, { day: (a) => { sent.push(a.how); return Promise.resolve(answer); } });
    const undo = load("back").mount(Object.create(stage.std, { game: { value: game } }), stage.store, act);
    const all = (cls, n = stage.document.body, out = []) => {
        if (n.nodeType === 1 && (" " + n.className + " ").includes(" " + cls + " "))
            out.push(n);
        (n.childNodes || []).forEach((c) => all(cls, c, out));
        return out;
    };
    const buttons = () => all("test-button").concat(all("mp-button"));
    return {
        stage, sent, undo, before, blockers,
        set: (more) => stage.set(set(more)),
        button: () => buttons().map((b) => plain(b.textContent)).join(" "),
        box: () => all("test-box").map((b) => b.textContent).join(" "),
        answers: () => all("test-answer").map((b) => b.textContent),
        async open() { buttons()[0].click(); await stage.run(50); },
        async answer(n) { all("test-answer")[n].click(); await stage.run(50); },
        async press(name) {
            const took = [true, false].map((down) => [...blockers].map((f) => f({ inputName: name, button: { isPressed: () => down } })).some(Boolean));
            await stage.run(50);
            return took;
        },
    };
}

test("an older day the host's game opened is asked about at once, with the room's day first", async () => {
    const w = await world();
    await w.stage.run(3000);
    assert.match(w.box(), /opened an older day.*18 Feb 2024.*28 Feb 2024/);
    assert.deepEqual(w.answers(), ["Open 28 Feb 2024", "Go back to 18 Feb 2024"]);
    assert.equal(w.button(), "");
    await w.answer(0);
    assert.deepEqual([w.box(), w.sent], ["", ["keep_day"]]);
    w.undo();
    await w.stage.run(1000);
    assert.deepEqual(w.stage.left(), w.before);
    assert.equal(w.blockers.size, 0);
});

test("going back says what it costs and takes a second yes", async () => {
    const w = await world();
    await w.stage.run(3000);
    await w.answer(1);
    assert.match(w.box(), /Go back to 18 Feb 2024\?.*Everyone loses 10 days\./);
    assert.deepEqual([w.answers(), w.sent], [["Keep 28 Feb 2024", "Go back"], []]);
    await w.answer(1);
    assert.deepEqual(w.sent, ["go_back"]);
});

test("a question nobody answers closes, and the button and the right stick open it again", async () => {
    const w = await world();
    await w.stage.run(63000);
    assert.deepEqual([w.box(), w.button(), w.sent], ["", "Choose the room's day", []]);
    assert.deepEqual(await w.press("R3"), [true, true]);
    assert.notEqual(w.box(), "");
});

test("after going back the host can return to the later day, until the next day passes", async () => {
    const w = await world({ live: { undo_back: "2024-02-28" }, answer: { ok: false, reason: "The room is busy." } });
    await w.stage.run(5000);
    assert.deepEqual([w.box(), w.button()], ["", "Return to 28 Feb 2024"]);
    await w.open();
    await w.answer(1);
    assert.deepEqual([w.box(), w.sent], ["", []]);
    await w.open();
    await w.answer(0);
    assert.deepEqual([w.sent, w.button()], [["undo_back"], "The room is busy."]);
    w.set({ undo_back: null });
    await w.stage.run(3000);
    assert.deepEqual([w.box(), w.button()], ["", ""]);
});

test("the button waits while the chat covers the page", async () => {
    const w = await world({ live: { undo_back: "2024-02-28" } });
    await w.stage.run(5000);
    const panel = w.stage.document.createElement("div");
    panel.className = "mp-chat-panel";
    w.stage.document.body.appendChild(panel);
    await w.stage.run(300);
    assert.deepEqual([w.button(), await w.press("R3")], ["", [false, false]]);
    w.stage.document.body.removeChild(panel);
    await w.stage.run(300);
    assert.equal(w.button(), "Return to 28 Feb 2024");
});

test("a guest is asked nothing, and the way on without a player comes first", async () => {
    const guest = await world({ host: false });
    await guest.stage.run(5000);
    assert.deepEqual([guest.box(), guest.button()], ["", ""]);
    const w = await world({ live: { undo_back: "2024-02-28" }, without: true });
    await w.stage.run(5000);
    assert.equal(w.button(), "");
    assert.deepEqual(await w.press("R3"), [false, false]);
});

test("the question waits while the host is asked about going on without a player", async () => {
    let asking = true;
    const w = await world({ asking: () => asking });
    await w.stage.run(20000);
    assert.equal(w.box(), "");
    asking = false;
    await w.stage.run(3000);
    assert.match(w.box(), /opened an older day/);
});
