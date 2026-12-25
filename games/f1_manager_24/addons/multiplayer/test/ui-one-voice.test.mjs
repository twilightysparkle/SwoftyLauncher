import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";
import { createStage } from "./ui-rules-stage.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer");

// main.js's own strip, which stands in for the screens that are off.
function oldStrip(std, room) {
    const source = fs.readFileSync(path.join(root, "main.js"), "utf8");
    const opened = source.replace("createLaunch: createLaunch,", "createLaunch: createLaunch, Strip: Strip, use: function (c, u) { client = c; UI = u; },");
    assert.notEqual(opened, source);
    let addon = null;
    vm.runInNewContext(opened, { define: (_d, make) => { addon = make({}, {}); }, setTimeout, clearTimeout, Date: { now: () => room.now * 1000 } });
    const live = () => (room.doc && room.doc.live) || null;
    const me = () => (live() ? live().members.find((m) => m.id === live().me) : null) || null;
    const client = { doc: room.doc, live, me, fresh: () => [], waitingFor: () => live().members.filter((m) => !m.ready && !m.spectator), continued: 0, busy: null };
    const flat = (v) => (Array.isArray(v) ? v.map(flat).join(" ") : v === null || v === undefined || v === false ? "" : typeof v === "object" ? flat(v.kids) : String(v));
    return {
        use: (frame) => addon.use(client, frame),
        words: () => { const tree = addon.Strip({ std: { h: (type, props, ...kids) => ({ type, props, kids }) } }); return tree ? flat(tree).replace(/\s+/g, " ").trim() : ""; },
    };
}

// All the screens that are on, in one page with one copy of every file, as the frame loads them.
async function page(name, { off = "", setup = false, ms = 8000 } = {}) {
    const room = JSON.parse(fs.readFileSync(path.join(here, "rooms", name + ".json"), "utf8"));
    const stage = createStage({ room, screen: setup ? "other" : undefined });
    // The set-up before a session: in the race weekend's view, but not on the race screen.
    const screen = { current: "other", view: "RaceWeekend", weekend: "PreSession", covered: false, is: (id) => id === "other" };
    const parts = {
        "project/modules/dialogsModule/components/HorizontalDialogBox": { ModalHorizontalDialogBox: (p) => p.showDialog ? stage.std.h("div", { className: "TestDialogBox" }, p.title) : null },
        "project/modules/dialogsModule/data/DialogTypes": { EDialogStatus: {} },
        "project/utils/VoltaLayerPriority": { VoltaLayerPriority: {} },
    };
    const game = Object.assign({}, stage.std.game, { require: (id) => (parts[id] ? Promise.resolve(parts[id]) : stage.std.game.require(id)) });
    const base = Object.create(stage.std, { game: { value: game } });
    const std = setup ? Object.create(base, { screen: { value: screen } }) : base;
    const made = {};
    const load = (id) => {
        if (id in made)
            return made[id];
        let out = null;
        const file = path.join(root, "mp", id + ".js");
        stage.context.define = (deps, f) => { out = f(...deps.map((d) => load(d.replace("./", "")))); };
        vm.runInContext(fs.readFileSync(file, "utf8"), stage.context, { filename: file });
        return (made[id] = out);
    };
    stage.useStore(load("store"));
    const errors = [];
    const strip = oldStrip(std, room);
    const frame = load("index").create({ std, store: stage.store, act: stage.act, off: () => off, defer: (f) => f(), log: (l) => errors.push(l),
        load: (id, ok) => ok(load(id.replace("./mp/", ""))) });
    strip.use(frame);
    frame.sync(true);
    await stage.run(ms);
    const words = (prefix) => {
        const out = [];
        const walk = (n) => {
            if (n.nodeType === 1 && new RegExp("(^|\\s)" + prefix).test(String(n.className || "")))
                return out.push(n.textContent);
            (n.childNodes || []).forEach(walk);
        };
        walk(stage.document.body);
        return out.join(" ").trim();
    };
    const said = { link: words("f1m-link|mp-link"), waiting: words("f1m-wait"), strip: strip.words() };
    const ours = [];
    const look = (n) => {
        if (n.nodeType === 1 && /(^|\s)(f1m-|mp-)/.test(String(n.className || "")))
            return ours.push(n.className);
        (n.childNodes || []).forEach(look);
    };
    look(stage.document.body);
    const states = frame.states();
    const listeners = stage.left().listeners;
    const box = words("[A-Za-z]*DialogBox");
    frame.stop();
    return { said, box, ours, states, listeners, errors, speakers: Object.keys(said).filter((k) => said[k]) };
}

function switches() {
    return Object.fromEntries([...fs.readFileSync(path.join(root, "mp/index.js"), "utf8").matchAll(/^        \{ id: "([a-z]+)"/gm)].map((m) => [m[1], true]));
}

const ROOMS = ["paused-host", "paused-player", "host-gone", "not-live-guest", "not-live-host"];

for (const name of ROOMS) {
    test(name + ": the link line says it", async () => {
        const p = await page(name);
        assert.deepEqual(p.errors, []);
        assert.deepEqual(p.speakers, ["link"], JSON.stringify(p.said));
    });
    test(name + " on the set-up screen: one of them says it, not both", async () => {
        const p = await page(name, { setup: true });
        assert.deepEqual(p.errors, []);
        assert.equal(p.speakers.length, 1, JSON.stringify(p.said));
    });
    test(name + " with waiting off: the link line says it on the set-up screen too", async () => {
        assert.deepEqual((await page(name, { off: "waiting", setup: true })).speakers, ["link"]);
    });
    for (const setup of [false, true])
        test(name + (setup ? " on the set-up screen" : "") + " with the link line off: it is still explained, once", async () => {
            const p = await page(name, { off: "link", setup });
            assert.equal(p.speakers.length, 1, JSON.stringify(p.said));
            assert.ok(!p.speakers.includes("link"));
        });
    test(name + " with every screen off: the plain line says it", async () => {
        assert.deepEqual((await page(name, { off: Object.keys(switches()).join() })).speakers, ["strip"]);
    });
    test(name + ": no dialog opens over the game", async () => {
        assert.equal((await page(name, { ms: 120000 })).box, "");
    });
}

for (const name of ["session-start-host", "session-start-guest", "session-start-parts"])
    test(name + ": only the game's own start button speaks", async () => {
        const p = await page(name, { setup: true });
        assert.deepEqual([p.speakers, p.states.waiting], [[], "in"]);
    });

// What may stand on screen beside the game's own parts, without anyone opening it: each is one line or one small button.
const SMALL = {
    link: /^f1m-link/, without: /^f1m-without/, chat: /^mp-press mp-chat mp-chat-entry/, race: /^mp-rc-entry/, finish: /^f1m-finish-track/,
    deals: /^(?:mp-press )?mp-deals?-line/, live: /^mp-live/, speed: /^f1m-speed/,
};
const partOf = (c) => Object.keys(SMALL).find((k) => SMALL[k].test(c));

for (const f of fs.readdirSync(path.join(here, "rooms")).sort())
    test("as released, " + f.replace(".json", "") + ": only small parts lie over the game, each once, and only the chat hears keys", async () => {
        for (const setup of [false, true]) {
            const p = await page(f.replace(".json", ""), { setup, off: "without back" });
            assert.deepEqual(p.errors, []);
            const parts = p.ours.map((c) => partOf(c) || "unknown: " + c);
            assert.deepEqual(parts.filter((x) => /^unknown/.test(x)), []);
            assert.equal(new Set(parts).size, parts.length, parts.join());
            assert.ok(!parts.includes("finish") || /^finish/.test(f), "the result's line only after a session");
            assert.ok(p.speakers.length <= 1);
            // deals, race, without and back keep one listener each: Escape out of their own page, and only while that is stuck.
            assert.equal((await page(f.replace(".json", ""), { setup, off: "without back chat deals race" })).listeners, 0);
        }
    });

// The one thing that comes on top: the host's way past a player the room waits for.
for (const f of fs.readdirSync(path.join(here, "rooms")).sort())
    test("as released, " + f.replace(".json", "") + ": only a host the room lets go on gets a button for it, and no question opens by itself", async () => {
        const live = (JSON.parse(fs.readFileSync(path.join(here, "rooms", f), "utf8")).doc || {}).live;
        const me = live && (live.members || []).find((m) => m.id === live.me);
        for (const setup of [false, true]) {
            const p = await page(f.replace(".json", ""), { setup });
            assert.deepEqual(p.errors, []);
            const chooses = !!(live && (live.older || live.undo_back) && me.host);
            const button = p.ours.some((c) => /^f1m-without/.test(c));
            assert.ok(!button || (me && me.host), "a guest has no such button");
            if (/^(?:host-can-go-on|paused-player)\.json$/.test(f))
                assert.ok(button, "the host is never stuck");
            assert.equal(p.box !== "", !!(chooses && live.older && !setup), "only an older day asks at once");
        }
    });

test("each screen can be switched off alone, and the others stay in without an error", async () => {
    for (const room of ["guest-waiting", "race-host", "finish"])
        for (const id of Object.keys(switches())) {
            const p = await page(room, { off: id, ms: 3000 });
            assert.deepEqual([p.errors, p.states[id]], [[], "off"], room + " without " + id);
        }
});

test("the career's Continue belongs to days and the race weekend's to waiting", async () => {
    const wraps = async (id, view) => {
        const seen = [];
        const stage = createStage({ room: JSON.parse(fs.readFileSync(path.join(here, "rooms", "session-start-guest.json"), "utf8")), screen: "other" });
        const made = {};
        const load = (n) => {
            if (n in made)
                return made[n];
            let out = null;
            stage.context.define = (deps, f) => { out = f(...deps.map((d) => load(d.replace("./", "")))); };
            vm.runInContext(fs.readFileSync(path.join(root, "mp", n + ".js"), "utf8"), stage.context, { filename: n });
            if (n === "native") {
                const create = out.create;
                out = Object.assign({}, out, { create: (std) => { const n = create(std); return Object.assign({}, n, { wrap: (...a) => { seen.push(a[1]); return n.wrap(...a); } }); } });
            }
            return (made[n] = out);
        };
        stage.useStore(load("store"));
        const screen = { current: "other", view, weekend: "PreSession", covered: false, is: () => false };
        const undo = load(id).mount(Object.create(stage.std, { screen: { value: screen } }), stage.store, stage.act);
        await stage.run(500);
        undo();
        return seen.filter((n) => /Continue/.test(n));
    };
    assert.deepEqual(await wraps("days", "RaceWeekend"), []);
    assert.deepEqual(await wraps("waiting", "RaceWeekend"), ["_ContinueButton"]);
    assert.deepEqual(await wraps("days", "TeamManagement"), ["ContinueButtonContainer"]);
    assert.deepEqual(await wraps("waiting", "TeamManagement"), []);
    assert.deepEqual(await wraps("targets", "TeamManagement"), ["_ContinueButton"]);
    assert.deepEqual(await wraps("targets", "RaceWeekend"), []);
});
