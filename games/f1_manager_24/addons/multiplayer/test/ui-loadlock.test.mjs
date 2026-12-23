import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";
import { createStage } from "./ui-rules-stage.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const mp = path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer/mp");
const SCREENS = { PreSession: 0, SessionOverview: 8, Race: 1, CarSetup: 22 };
const OPTIONS = "UI_ToggleOptions";
const LOADS = "The host's career is loading";

const importing = (doc) => { doc.doc.live.not_live_kind = "importing"; };
const roomWith = (...changes) => {
    const doc = JSON.parse(fs.readFileSync(path.join(here, "rooms", "session-start-guest.json"), "utf8"));
    changes.forEach((c) => c(doc));
    return doc;
};

async function world({ room = roomWith(importing), view = "RaceWeekend", screen = "PreSession", nothing = [], menu = null } = {}) {
    const stage = createStage({ room });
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
    const signal = () => {
        const all = new Set();
        return { all, add: (f) => all.add(f), remove: (f) => all.delete(f) };
    };
    const blockers = signal();
    const moves = signal();
    const toasts = [];
    const orders = signal();
    let writing = false;
    let at = SCREENS[screen];
    class Continue { render(p) { return stage.std.h("div", { label: p.label, subLabel: p.subLabel, disabled: p.disabled }); } }
    const parts = {
        "common/core/Input": { onShouldBlockInput: blockers, isTextInputOccurring: () => writing },
        "project/utils/VoltaInput": { VoltaInput: { ToggleOptions: OPTIONS } },
        "project/components/ContinueButton": { _ContinueButton: Continue },
        "project/utils/RaceWeekendNavigation": { onChange: moves, get: () => at },
        "project/data/RaceWeekendScreens": { ScreenID: Object.fromEntries(Object.entries(SCREENS).flatMap(([n, id]) => [[n, id], [id, n]])) },
        "project/utils/NotificationsService": { show: (...a) => toasts.push(a) },
    };
    nothing.forEach((id) => { delete parts[id]; });
    const game = Object.assign({}, stage.std.game, { require: (id) => (parts[id] ? Promise.resolve(parts[id]) : Promise.reject(new Error(id + " is not here"))) });
    const std = Object.create(stage.std, { game: { value: game }, screen: { value: { view, current: "other" } },
        native: { value: { on: (name, f) => { assert.equal(name, "race.local_command"); orders.add(f); return { remove: () => orders.remove(f) }; } } } });
    if (menu)
        Object.defineProperty(std, "menu", { value: menu });
    const before = stage.left();
    const undo = load("loadlock").mount(std, stage.store, stage.act);
    await stage.run(600);
    const w = {
        stage, toasts, undo, before, blockers: blockers.all, orders: orders.all,
        order: (command) => [...orders.all].forEach((f) => f({ car: 1, command })),
        writes: (on) => { writing = on; },
        place(...names) {
            const all = names.map((name) => Object.assign(stage.document.createElement("div"), { className: name }));
            all.reduce((outer, inner) => outer.appendChild(inner) && inner, stage.document.body);
            return { inner: all[all.length - 1], remove: () => all[0].remove() };
        }, model: load("loadlock").model,
        key: (inputName = "UI_Select") => [...blockers.all].map((f) => f({ inputName, button: { isPressed: () => true } })).some(Boolean),
        mouse(type = "mousedown", target = stage.document.body) {
            let taken = false;
            stage.document.dispatchEvent({ type, target, stopImmediatePropagation: () => { taken = true; }, preventDefault() { } });
            return taken;
        },
        button: () => new Continue().render({ label: "[START]", subLabel: "Bahrain" }, {}).attributes,
        async goes(name) {
            at = SCREENS[name];
            [...moves.all].forEach((f) => f({ screenID: at }));
            await stage.run(600);
        },
        async says(...changes) {
            stage.set(roomWith(...changes));
            await stage.run(600);
        },
        // The launcher answers every 2 s for `ms`.
        async keepsSaying(ms, ...changes) {
            for (let t = 0; t < ms; t += 2000) {
                stage.set(roomWith(...changes));
                await stage.run(2000);
            }
        },
        layer(priority, shows) {
            const box = stage.document.createElement("div");
            const layer = stage.document.createElement("div");
            box.className = "LayerCollection";
            layer.setAttribute("layerPriority", String(priority));
            if (shows)
                layer.appendChild(Object.assign(stage.document.createElement("div"), { className: shows }));
            box.appendChild(layer);
            stage.document.body.appendChild(box);
            return () => box.remove();
        },
        isLocked(why) {
            assert.deepEqual([w.key(), w.mouse(), w.mouse("click"), w.button().disabled], [true, true, true, true], why);
            assert.ok(String(w.button().label).includes(LOADS), why);
        },
        isOpen(why) {
            assert.deepEqual([w.key(), w.mouse(), w.mouse("click")], [false, false, false], why);
            assert.deepEqual([w.button().label, w.button().subLabel, w.button().disabled], ["[START]", "Bahrain", undefined], why);
        },
    };
    return w;
}

test("a guest can't set up its cars while the host's career loads, and can again when it is in", async () => {
    const w = await world();
    w.isLocked("the set-up screen");
    await w.goes("CarSetup");
    w.isLocked("a page of the set-up");
    await w.goes("SessionOverview");
    w.isOpen("the overview has nothing to lose");
    await w.goes("PreSession");
    w.isLocked("back again");
    await w.says();
    w.isOpen("the career is in");
    assert.equal(w.blockers.size, 0, "nothing listens to the game's input any more");
});

test("only a guest is held: no host, no spectator, and nobody in another view", async () => {
    const own = (change) => (doc) => change(doc.doc.live.members.find((m) => m.id === doc.doc.live.me), doc);
    (await world({ room: roomWith(importing, own((me) => { me.host = true; })) })).isOpen("the host");
    (await world({ room: roomWith(importing, (doc) => { doc.doc.room.host = true; }) })).isOpen("the host by the room's word");
    (await world({ room: roomWith(importing, own((me) => { me.spectator = true; })) })).isOpen("a spectator");
    (await world({ room: roomWith(importing, (doc) => { doc.doc.live.me = "nobody"; }) })).isOpen("a player the room doesn't name");
    (await world({ view: "TeamManagement" })).isOpen("the career's screens");
    (await world({ room: { doc: { room: null } } })).isOpen("a player alone");
});

for (const [name, change] of Object.entries({
    "the room is closed": (doc) => { doc.doc.link = { state: "closed" }; },
    "the player left the room": (doc) => { doc.doc.room = null; doc.doc.live = null; },
    "the link is down": (doc) => { doc.doc.link = { state: "down" }; },
    "the room says nothing of the link": (doc) => { delete doc.doc.link; },
    "the room's module starts again": (doc) => { doc.doc.live.not_live_kind = "starting"; },
    "the room's module says nothing of the live session": (doc) => { doc.doc.live = null; },
    "the load failed": (doc) => { doc.doc.live.not_live_kind = "joining"; },
    "the host is gone": (doc) => { doc.doc.live.not_live_kind = null; doc.doc.live.host_left = true; },
    "the launcher doesn't answer": (doc) => { doc.error = "The launcher isn't answering."; },
}))
    test("it opens when " + name, async () => {
        const w = await world();
        w.isLocked("before");
        await w.says(importing, change);
        w.isOpen(name);
    });

test("it opens when no word comes any more, without a new one", async () => {
    const w = await world();
    await w.stage.run(8000);
    w.isLocked("a late answer is none that is missing");
    await w.stage.run(3000);
    w.isOpen("nothing heard for more than 10 s");
    await w.says(importing);
    w.isLocked("the launcher is back, and the career still loads");
});

test("it opens after its own time, and stays open for the same load", async () => {
    const w = await world();
    assert.ok(w.model.LIMIT_MS > 100000, "longer than the core waits");
    await w.keepsSaying(106000, importing);
    w.isLocked("the core may still wait");
    await w.keepsSaying(6000, importing);
    w.isOpen("its time is over");
    await w.stage.run(12000);
    await w.keepsSaying(20000, importing);
    w.isOpen("a word that was missing gives it no new time");
    await w.says();
    await w.says(importing);
    w.isLocked("another load has its own time");
});

test("the time goes on while the word is missing", async () => {
    const w = await world();
    await w.keepsSaying(60000, importing);
    await w.stage.run(30000);
    w.isOpen("nothing heard");
    await w.keepsSaying(10000, importing);
    w.isLocked("100 s");
    await w.keepsSaying(12000, importing);
    w.isOpen("112 s");
});

test("the options menu and the game's dialogs stay usable", async () => {
    const w = await world();
    assert.equal(w.key(OPTIONS), false);
    const cog = w.stage.document.createElement("div");
    cog.className = "StatusBar_settings SettingsButton_root";
    const icon = w.stage.document.createElement("div");
    cog.appendChild(icon);
    w.stage.document.body.appendChild(cog);
    assert.equal(w.mouse("click", icon), false);
    for (const [priority, usable] of [[1, true], [5, true], [10, true], [2, false], [12, false]]) {
        const close = w.layer(priority);
        assert.deepEqual([w.key(), w.mouse()], [!usable, !usable], "layer " + priority);
        close();
    }
    w.isLocked("closed again");
});

test("the tutorial's layer opens it only while it shows a step or a help page", async () => {
    const w = await world();
    for (const [shows, locked] of [[null, true], ["TutorialsModule_root", true], ["TutorialObjective_root", true], ["TutorialComms_root", false], ["HelpScreen_root", false]]) {
        const close = w.layer(9, shows);
        assert.deepEqual([w.key(), w.mouse()], [locked, locked], String(shows));
        close();
    }
});

test("the chat and the room's page stay usable, and the set-up under them doesn't", async () => {
    const menu = { isOpen: false };
    const w = await world({ menu });
    for (const root of ["swofty-root", "swofty-menu-root"]) {
        const over = w.place(root, "anything");
        assert.deepEqual([w.mouse("mousedown", over.inner), w.mouse("click", over.inner), w.mouse()], [false, false, true], root);
        over.remove();
    }
    w.toasts.length = 0;
    await w.keepsSaying(8000, importing);
    w.writes(true);
    assert.equal(w.key(), true, "what is typed doesn't reach the set-up");
    w.writes(false);
    const panel = w.place("swofty-root", "mp-chat mp-chat-panel");
    assert.equal(w.key(), true);
    panel.remove();
    assert.equal(w.toasts.length, 0, "typing is no try to set a car up");
    menu.isOpen = true;
    assert.equal(w.key(), false, "the room's page takes the pad");
    menu.isOpen = false;
    w.isLocked("closed again");
});

test("a career that waits for another save locks nothing, and has its own time once it loads", async () => {
    const held = (doc) => { doc.doc.live.career_held = true; };
    const w = await world({ room: roomWith(importing, held) });
    w.isOpen("it waits for the player");
    await w.keepsSaying(120000, importing, held);
    await w.says(importing, (doc) => { doc.doc.live.career_held = false; });
    w.isLocked("it loads");
    await w.keepsSaying(100000, importing);
    w.isLocked("the wait didn't count");
});

test("what the guest changed before is said to be replaced, once, and only if there is something", async () => {
    const texts = (w) => w.toasts.map((t) => t[4].description.attributes.said);
    const REPLACED = "It replaces what you changed here";
    const w = await world({ room: roomWith() });
    w.order("setup_preview");
    await w.goes("SessionOverview");
    await w.goes("PreSession");
    assert.deepEqual(texts(w), []);
    await w.says(importing);
    assert.deepEqual(texts(w), [REPLACED]);
    w.isLocked("and locked");
    await w.says();
    await w.says(importing);
    assert.deepEqual(texts(w), [REPLACED], "not again");

    const over = await world({ room: roomWith() });
    over.order("fuel_load");
    await over.goes("SessionOverview");
    await over.says(importing);
    await over.says();
    await over.goes("PreSession");
    await over.says(importing);
    assert.deepEqual(texts(over), [], "an earlier load took it");

    const none = await world({ room: roomWith() });
    none.order("pace");
    await none.says(importing);
    assert.deepEqual(texts(none), [], "an order that is no set-up");
    const raced = await world({ room: roomWith() });
    raced.order("fuel_load");
    await raced.goes("Race");
    raced.order("tyre_select");
    await raced.goes("PreSession");
    await raced.says(importing);
    assert.deepEqual(texts(raced), [], "a session was driven with it");
});

test("a press is answered with one of the game's own messages, not with one per press", async () => {
    const w = await world({ screen: "CarSetup" });
    assert.equal(w.toasts.length, 0);
    w.key();
    w.key();
    w.mouse();
    assert.deepEqual(w.toasts.map((t) => t[0]), [LOADS]);
    await w.keepsSaying(8000, importing);
    w.key();
    assert.equal(w.toasts.length, 2);
});

test("a game without one of the parts it needs keeps the rest", async () => {
    for (const id of ["common/core/Input", "project/utils/VoltaInput"]) {
        const w = await world({ nothing: [id] });
        assert.deepEqual([w.key(), w.mouse(), w.button().disabled], [false, true, true], id);
    }
    const w = await world({ nothing: ["project/utils/RaceWeekendNavigation"] });
    w.isOpen("no lock on a screen nobody knows");
});

test("taking it out opens the screen and leaves nothing behind", async () => {
    const w = await world();
    w.isLocked("before");
    w.undo();
    w.isOpen("after");
    await w.stage.run(1000);
    assert.equal(w.blockers.size, 0);
    assert.equal(w.orders.size, 0);
    assert.deepEqual(w.stage.left(), w.before);
    assert.deepEqual(w.stage.errors, []);
});
