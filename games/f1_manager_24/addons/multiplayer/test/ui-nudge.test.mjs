import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";
import { createStage } from "./ui-rules-stage.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const mp = path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer/mp");
const member = (doc, id) => doc.doc.live.members.find((m) => m.id === id);
const ready = (id, on = true) => (doc) => {
    member(doc, id).ready = on;
    const others = doc.doc.live.day.waiting_for.filter((w) => w !== id);
    doc.doc.live.day.waiting_for = on ? others : others.concat(id);
};

// Four players on one day. Sky is this player and the only one who isn't ready.
function room(...changes) {
    const doc = JSON.parse(fs.readFileSync(path.join(here, "rooms", "host-can-go-on.json"), "utf8"));
    doc.doc.live.me = "u-sky";
    doc.doc.room.host = false;
    changes.forEach((c) => c(doc));
    return doc;
}

async function world({ start = room(), view = "TeamManagement", menu = null, nothing = [] } = {}) {
    const stage = createStage({ room: start });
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
    const toasts = [];
    const layers = stage.document.createElement("div");
    layers.className = "LayerCollection";
    stage.document.body.appendChild(layers);
    let writing = false;
    const parts = {
        "common/core/Input": { isTextInputOccurring: () => writing },
        "project/utils/NotificationsService": { show: (...a) => toasts.push(a) },
    };
    nothing.forEach((id) => { delete parts[id]; });
    const game = Object.assign({}, stage.std.game, { require: (id) => (parts[id] ? Promise.resolve(parts[id]) : Promise.reject(new Error(id + " is not here"))) });
    const std = Object.create(stage.std, { game: { value: game }, screen: { value: { view, current: "hub" } }, menu: { value: menu } });
    const mount = () => load("nudge").mount(std, stage.store, stage.act);
    const w = {
        stage, toasts, mount, undo: mount(),
        writes: (on) => { writing = on; },
        async says(...changes) {
            stage.set(room(...changes));
            await stage.run(100);
        },
        layer(priority, shows) {
            const layer = stage.document.createElement("div");
            layer.setAttribute("layerPriority", String(priority));
            if (shows)
                layer.appendChild(Object.assign(stage.document.createElement("div"), { className: shows }));
            layers.appendChild(layer);
            return () => layer.remove();
        },
    };
    await stage.run(100);
    return w;
}

test("the last player is told after twenty seconds, by the game's own notification, once", async () => {
    const w = await world();
    await w.stage.run(19000);
    assert.equal(w.toasts.length, 0, "not at once");
    await w.stage.run(2000);
    assert.equal(w.toasts.length, 1);
    const [title, status, icon, sound, , options] = w.toasts[0];
    assert.deepEqual([title, status, icon, sound], ["Everyone is waiting for you", 0, "img/icons/timer.svg", undefined], "the game picks the sound that goes with the colour");
    assert.ok(options.duration >= 3000);
    await w.stage.run(120000);
    assert.equal(w.toasts.length, 1);
});

test("once for a day, also when the page comes again or the press is taken back, and again on the next day", async () => {
    const w = await world();
    await w.stage.run(21000);
    w.undo();
    w.mount();
    await w.stage.run(30000);
    await w.says(ready("u-sky"));
    await w.says();
    await w.stage.run(30000);
    assert.equal(w.toasts.length, 1);
    await w.says((doc) => { doc.doc.live.day.date = "2027-03-09"; });
    await w.stage.run(21000);
    assert.equal(w.toasts.length, 2);
});

test("the twenty seconds count from the last other player's press", async () => {
    const w = await world({ start: room(ready("u-ash", false)) });
    await w.stage.run(30000);
    assert.equal(w.toasts.length, 0, "two are missing");
    await w.says();
    await w.stage.run(18000);
    assert.equal(w.toasts.length, 0);
    await w.says(ready("u-ash", false));
    await w.stage.run(5000);
    await w.says();
    await w.stage.run(18000);
    assert.equal(w.toasts.length, 0, "they start again");
    await w.stage.run(3000);
    assert.equal(w.toasts.length, 1);
});

test("the host is told like any other player", async () => {
    const w = await world({ start: room(ready("u-sky"), ready("u-robin", false), (doc) => { doc.doc.live.me = "u-robin"; }) });
    await w.stage.run(21000);
    assert.equal(w.toasts.length, 1);
});

const live = (change) => (doc) => Object.assign(doc.doc.live, change);
const day = (change) => (doc) => Object.assign(doc.doc.live.day, change);
for (const [name, change] of Object.entries({
    "the player is ready": ready("u-sky"),
    "the days run": day({ advancing: true }),
    "the day goes on by itself anyway": day({ auto: { at_ms: 1800000060000, without: ["u-sky"] } }),
    "the room goes into a race weekend": day({ entering: { id: "e1", step: "you", go: false } }),
    "a race weekend is on": live({ race: { session: null } }),
    "the host's career loads": live({ not_live: "The career loads.", not_live_kind: "importing" }),
    "the player's own career loads": (doc) => { member(doc, "u-sky").career = "loading"; },
    "the room is paused": live({ paused: { by: "u-ash" } }),
    "the host is gone": live({ host_left: true }),
    "the link is down": (doc) => { doc.doc.link = { state: "down" }; },
    "the launcher doesn't answer": (doc) => { doc.error = "The launcher isn't answering."; },
    "the player only watches": (doc) => { member(doc, "u-sky").spectator = true; },
    "nobody else is there": (doc) => doc.doc.live.members.forEach((m) => { m.connected = m.id === "u-sky"; }),
}))
    test("nothing is said when " + name, async () => {
        const w = await world({ start: room(change) });
        await w.stage.run(30000);
        assert.equal(w.toasts.length, 0);
        await w.says();
        await w.stage.run(21000);
        assert.equal(w.toasts.length, 1, "it is said once that is over");
    });

test("a dialog, a menu, a tutorial or a text field keeps it back until some seconds after it is closed", async () => {
    const w = await world();
    await w.stage.run(15000);
    for (const open of [() => w.layer(10), () => w.layer(5), () => w.layer(9, "TutorialComms_root"), () => { w.writes(true); return () => w.writes(false); }]) {
        const close = open();
        await w.stage.run(25000);
        assert.equal(w.toasts.length, 0);
        close();
        await w.stage.run(2000);
        assert.equal(w.toasts.length, 0, "not right after it is closed");
    }
    w.layer(12);
    w.layer(9);
    await w.stage.run(5000);
    assert.equal(w.toasts.length, 1, "the game's notifications and an empty tutorial are no dialog");
});

test("the addon menu keeps it back too", async () => {
    const menu = { isOpen: true };
    const w = await world({ menu });
    await w.stage.run(25000);
    assert.equal(w.toasts.length, 0);
    menu.isOpen = false;
    await w.stage.run(7000);
    assert.equal(w.toasts.length, 1);
});

test("a day that is over while a dialog is open is not told afterwards", async () => {
    const w = await world();
    const close = w.layer(10);
    await w.stage.run(25000);
    await w.says(ready("u-sky"));
    close();
    await w.stage.run(25000);
    assert.equal(w.toasts.length, 0);
});

test("only on the career's pages, and never without the game's notifications", async () => {
    const weekend = await world({ view: "RaceWeekend" });
    await weekend.stage.run(25000);
    assert.equal(weekend.toasts.length, 0);
    const without = await world({ nothing: ["project/utils/NotificationsService"] });
    await without.stage.run(25000);
    assert.deepEqual([without.toasts.length, without.stage.errors.length], [0, 0]);
    const noInput = await world({ nothing: ["common/core/Input"] });
    await noInput.stage.run(25000);
    assert.equal(noInput.toasts.length, 1);
});

test("leaving the room before the twenty seconds are over says nothing", async () => {
    const w = await world();
    await w.stage.run(5000);
    w.undo();
    await w.stage.run(25000);
    assert.equal(w.toasts.length, 0);
});
