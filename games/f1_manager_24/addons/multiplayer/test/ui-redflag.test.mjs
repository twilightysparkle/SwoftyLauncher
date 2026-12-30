import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { layer, speedSign } from "./layer-module.mjs";
import { nativeModule } from "./native-module.mjs";
import { placeIn } from "./place-module.mjs";
import { fileURLToPath } from "node:url";

const root = path.join(path.dirname(fileURLToPath(import.meta.url)), "../ui/swofty/addons/swofty.f1m-multiplayer");
const plain = (x) => JSON.parse(JSON.stringify(x));
const ORDER = "Red flag. Order tyres and repairs for both cars now. The race restarts without asking you.";
const orderFor = (name) => ORDER.replace("both cars", name);

const CARS = [[2, 1, "Moss"], [3, 1, "Clark"], [4, 2, "Hill"], [5, 2, "Rindt"], [6, 3, "Lauda"], [7, 3, "Hunt"]];
const MEMBERS = { h: { name: "Hana", team: 1, host: true }, a: { name: "Ari", team: 2 }, b: { name: "Bo", team: 3 } };

// A race of a host and guests, each with the page's own module, over one room that carries topics as the real one does:
// a guest's report only to the host, the host's word to everyone who is connected.
function room(...guests) {
    const r = { now: 1766450000000, serial: 0, pages: {}, members: ["h", ...guests].map((id) => ({ id, connected: true, ...MEMBERS[id] })), time: 1000, sent: [], refuse: false };
    const deliver = (id, topic, from, body) => {
        const p = r.pages[id];
        p && p.topics.push(plain({ id: ++r.serial, topic, from: MEMBERS[from].name, from_id: from, body, at: r.now }));
    };
    r.open = (id) => {
        class FakeDate extends Date { static now() { return r.now; } }
        // `layers`: the game's own, the tutorial's always among them. `refuses`: a game that stays where it is.
        const page = { id, at: 2, went: [], topics: [], polls: new Set(), engine: {}, screens: [], orders: [], layers: [layer(9)], traced: [], refuses: false };
        page.nav = { get: () => page.at, set: (screen, props) => { page.at = page.refuses ? page.at : screen; page.went.push([screen, props.playerCar]); } };
        let module = null;
        const document = {
            querySelector: (what) => (page.screens.some((s) => what.includes(s)) ? {} : null),
            getElementsByClassName: (name) => (name === "LayerCollection" ? [{ children: page.layers }] : []),
        };
        vm.runInNewContext(fs.readFileSync(path.join(root, "mp/redflag.js"), "utf8"), { define: (_d, f) => { module = f(page.place = placeIn({ document }), nativeModule(document)); }, Date: FakeDate, document });
        const mine = r.members.find((m) => m.id === id);
        page.session = { inSession: true, kind: "race", stageName: "Race", lap: 12, redFlag: false, raceTime: r.time };
        page.cars = CARS.map(([carId, teamId, lastName]) => ({ carId, teamId, isPlayer: teamId === mine.team, finished: false, status: "running", driver: { lastName } }));
        const std = {
            screen: { view: "RaceWeekend" },
            race: { session: page.session, cars: page.cars },
            events: { on: (_n, f) => { page.polls.add(f); return { remove: () => page.polls.delete(f) }; } },
            h: (type, props, ...kids) => ({ type, props, kids: kids.flat() }),
            ui: { mount: (slot, part) => { page.slot = slot; page.part = part; return { remove: () => { page.part = null; } }; } },
            game: { data: { get: ([, car], prop) => (prop === "index" ? page.cars.filter((c) => c.isPlayer)[Number(car.slice(-1)) - 1]?.carId : null) },
                require: async (id) => (page.nav && /RaceWeekend(Navigation|Screens)$/.test(id) ? { ...page.nav, ScreenID: { Race: 2, PitOptions: 3 } } : { SimpleButton: "game's button", getInputMethod: () => page.input || "MouseAndKeyboard" }), engine: { on: (name, f) => { page.engine[name] = f; return { remove: () => delete page.engine[name] }; } } },
        };
        page.live = { me: id, members: r.members, race: { session: "Race", stands: true, orders: page.orders } };
        const act = {
            topic: async ({ topic, body }) => {
                r.sent.push(plain({ by: id, topic, body }));
                if (r.refuse)
                    return { ok: false };
                deliver("h", topic, id, body);
                if (topic === "racecontrol.fia")
                    r.members.filter((m) => m.id !== "h" && m.connected).forEach((m) => deliver(m.id, topic, id, body));
                return { ok: true };
            },
        };
        page.redflag = module;
        act.trace = (line) => page.traced.push(line.replace(/red flag [^:]+: /, ""));
        page.stop = module.mount(std, { get: () => ({ live: page.live, topics: page.topics }) }, act);
        page.buttons = () => ((page.part && page.part()) || { kids: [] }).kids;
        page.text = (beside) => module.text(!!beside);
        r.pages[id] = page;
        return page;
    };
    r.members.forEach((m) => r.open(m.id));
    r.run = async (ms = 3000) => {
        for (let t = 0; t < ms; t += 250) {
            r.now += 250;
            Object.values(r.pages).forEach((p) => { p.session.raceTime = r.time; [...p.polls].forEach((f) => f()); });
            await new Promise(setImmediate);
        }
    };
    r.red = async () => {
        r.pages.h.session.redFlag = true;
        await r.run();
    };
    let order = 0;
    r.order = (id, car, command = "pit_request", state = "ok") => r.pages[id].orders.push({ id: ++order, car, command, state, pressed_at: r.now, at: r.now });
    r.host = () => r.pages.h.text();
    return r;
}

test("one guest hears of a red flag at once, car by car until the host's game has each stop", async () => {
    const r = room("a");
    await r.run();
    assert.deepEqual([r.host(), r.pages.a.text(), r.sent.length], [null, null, 0]);
    await r.red();
    assert.equal(r.pages.a.text(), ORDER);
    assert.equal(r.host(), "Red flag. Ari is choosing tyres: nothing ordered yet. Restart when they're ready.");
    r.order("a", 4, "pit_request", "sent");
    await r.run();
    assert.equal(r.pages.a.text(), ORDER, "sent is not taken");
    r.pages.a.orders[0].state = "ok";
    await r.run();
    assert.equal(r.pages.a.text(), orderFor("Rindt"));
    assert.equal(r.host(), "Red flag. Ari is choosing tyres: 1 of 2 cars ordered. Restart when they're ready.");
    r.order("a", 5);
    await r.run();
    assert.equal(r.pages.a.text(), null);
    assert.equal(r.host(), "Red flag. Ari has ordered. You can restart.");
    const count = r.sent.length;
    await r.run(60000);
    assert.equal(r.sent.length, count, "nothing more is sent while the race stands");
});

test("several guests: the host sees who is still choosing, and each guest only hears of their own cars", async () => {
    const r = room("a", "b");
    await r.red();
    assert.equal(r.host(), "Red flag. Ari is choosing tyres: nothing ordered yet. Bo is choosing tyres: nothing ordered yet. Restart when they're ready.");
    r.order("b", 6);
    r.order("b", 7);
    await r.run();
    assert.equal(r.pages.a.text(), ORDER);
    assert.equal(r.pages.b.text(), null);
    assert.equal(r.host(), "Red flag. Ari is choosing tyres: nothing ordered yet. Bo has ordered. Restart when they're ready.");
    r.order("a", 4);
    r.order("a", 5);
    await r.run();
    assert.equal(r.host(), "Red flag. Ari and Bo have ordered. You can restart.");
});

test("a guest who comes back in the same red flag is not asked for what is ordered, and is for the rest", async () => {
    const r = room("a", "b");
    await r.red();
    r.order("a", 4);
    r.order("a", 5);
    r.order("b", 6);
    await r.run();
    for (const id of ["a", "b"]) {
        const m = r.members.find((x) => x.id === id);
        m.connected = false;
        r.pages[id].stop();
        delete r.pages[id];
        await r.run();
        m.connected = true;
        r.open(id);
        await r.run();
    }
    assert.equal(r.pages.a.text(), null, "their launcher and game have forgotten the orders, the host has not");
    assert.equal(r.pages.b.text(), orderFor("Hunt"));
    assert.equal(r.host(), "Red flag. Bo is choosing tyres: 1 of 2 cars ordered. Ari has ordered. Restart when they're ready.");
});

test("one press says that a car needs no stop, and the host reads ready", async () => {
    const r = room("a", "b");
    const [a, b] = [r.pages.a, r.pages.b];
    await r.run();
    assert.equal(a.buttons().length, 0);
    await r.red();
    assert.equal(a.slot, "raceweekend.top");
    assert.deepEqual(a.buttons().map((x) => x.props.label), ["No stop for Hill", "No stop for Rindt"]);
    assert.equal(a.buttons()[0].props.focusable, false, "it never takes the race's own controls from a pad");
    assert.equal(r.pages.h.buttons().length, 0);
    a.buttons()[0].props.onSelect();
    assert.equal(a.text(), orderFor("Rindt"), "at once");
    await r.run();
    assert.match(r.host(), /Ari is choosing tyres: 1 of 2 cars ready\./);
    r.order("a", 5);
    await r.run();
    assert.deepEqual([a.text(), a.buttons().length], [null, 0]);
    b.buttons()[1].props.onSelect();
    b.buttons()[0].props.onSelect();
    await r.run();
    assert.equal(r.host(), "Red flag. Ari and Bo are ready. You can restart.");
});

test("a guest with a pad is shown no button they can't press, and the line names none", async () => {
    const r = room("a");
    r.pages.a.input = "Gamepad";
    await r.red();
    assert.equal(r.pages.a.buttons().length, 0);
    assert.equal(r.pages.a.text(), ORDER);
    r.pages.a.input = "MouseAndKeyboard";
    assert.equal(r.pages.a.buttons().length, 2, "back to the mouse");
});

test("no stop needed lasts through a rejoin, gives way to an order and ends with its red flag", async () => {
    const r = room("a");
    await r.red();
    r.pages.a.buttons()[0].props.onSelect();
    await r.run();
    r.members[1].connected = false;
    r.pages.a.stop();
    assert.equal(r.pages.a.part, null);
    await r.run();
    r.members[1].connected = true;
    r.open("a");
    await r.run();
    assert.deepEqual(r.pages.a.buttons().map((x) => x.props.label), ["No stop for Rindt"]);
    r.order("a", 4);
    r.order("a", 5);
    await r.run();
    assert.equal(r.host(), "Red flag. Ari has ordered. You can restart.");
    r.pages.h.session.redFlag = false;
    r.time += 2;
    await r.run();
    assert.equal(r.pages.a.buttons().length, 0);
    r.time += 600;
    await r.red();
    assert.equal(r.pages.a.buttons().length, 2);
    r.pages.a.screens = [".StrategyView_root"];
    assert.equal(r.pages.a.buttons().length, 0, "they go with the line");
});

test("the end of the red flag takes both lines away, and the next one starts from nothing", async () => {
    const r = room("a");
    await r.red();
    r.order("a", 4);
    r.order("a", 5);
    await r.run();
    r.pages.h.session.redFlag = false;
    r.time += 2;
    await r.run();
    assert.deepEqual([r.host(), r.pages.a.text()], [null, null]);
    assert.equal(r.sent.at(-1).body.red_flag.on, false);
    const count = r.sent.length;
    await r.run(20000);
    assert.equal(r.sent.length, count, "its end is said once");
    r.time += 600;
    await r.red();
    assert.equal(r.pages.a.text(), ORDER, "the stops of the first red flag are used up");
    assert.equal(r.host(), "Red flag. Ari is choosing tyres: nothing ordered yet. Restart when they're ready.");
});

test("a mark the game leaves standing does not keep the lines, at any speed, and a new dialog brings them back", async () => {
    const r = room("a");
    await r.red();
    r.time += 16;
    await r.run();
    assert.deepEqual([r.host(), r.pages.a.text()], [null, null]);
    await r.run(20000);
    assert.equal(r.host(), null);
    r.time += 300;
    await r.run(250);
    r.pages.h.engine.ShowRedFlagModal();
    r.time += 20;
    await r.run();
    assert.equal(r.pages.a.text(), ORDER);
});

test("without the host's word a guest's line still ends with the race, the session or the host", async () => {
    const lines = async (change) => {
        const r = room("a");
        await r.red();
        assert.equal(r.pages.a.text(), ORDER);
        r.pages.h.stop();
        delete r.pages.h;
        change(r.pages.a, r);
        await r.run();
        return r.pages.a.text();
    };
    assert.equal(await lines((_a, r) => { r.time += 60; }), ORDER, "a guest's game may still be catching up");
    assert.equal(await lines((_a, r) => { r.time += 130; }), null);
    assert.equal(await lines((a) => { a.session.inSession = false; }), null);
    assert.equal(await lines((a) => { a.live.race.session = null; }), null);
    assert.equal(await lines((a) => { a.live.host_left = true; }), null);
});

test("the host's dialog has its middle and the pit screens have everything", async () => {
    const r = room("a");
    await r.red();
    const h = r.pages.h;
    assert.equal(h.text(true), null);
    h.screens = [".PitOptionsRedFlagModal_content"];
    assert.equal(h.text(false), null);
    assert.match(h.text(true), /^Red flag\. Ari is choosing/);
    for (const page of [h, r.pages.a]) {
        page.screens = [".StrategyView_root"];
        assert.deepEqual([page.text(false), page.text(true)], [null, null]);
        page.screens = [];
        assert.notEqual(page.text(false), null);
    }
});

test("only a race's red flag, only for cars still in it, and nothing for spectators or a host alone", async () => {
    const r = room("a");
    r.pages.h.session.kind = r.pages.a.session.kind = "qualifying";
    await r.red();
    assert.deepEqual([r.host(), r.pages.a.text(), r.sent.length], [null, null, 0]);
    r.pages.h.session.kind = r.pages.a.session.kind = "race";
    [r.pages.h, r.pages.a].forEach((p) => { p.cars[2].status = "dnf"; });
    await r.run();
    assert.equal(r.pages.a.text(), orderFor("Rindt"));
    [r.pages.h, r.pages.a].forEach((p) => { p.cars[3].status = "dnf"; });
    await r.run();
    assert.deepEqual([r.host(), r.pages.a.text()], [null, null]);
    const watching = room("a");
    watching.members[1].spectator = true;
    await watching.red();
    assert.deepEqual([watching.host(), watching.pages.a.text()], [null, null]);
    const alone = room();
    await alone.red();
    assert.equal(alone.host(), null);
});

test("a line longer than its two rows only names who is choosing", async () => {
    const r = room("a", "b");
    r.members[1].name = "Alexandria Featherst";
    r.members[2].name = "Bartholomew Longname";
    await r.red();
    assert.equal(r.host(), "Red flag. Alexandria Featherst and Bartholomew Longname are choosing tyres. Restart when they're ready.");
});

test("no stop buttons while the connection is in trouble, while the chat is open or without the game's screens", async () => {
    const r = room("a");
    await r.run();
    await r.red();
    const buttons = () => (r.pages.a.part ? r.pages.a.part() : null);
    assert.equal(buttons().kids.length, 2);
    r.pages.a.screens = ["mp-chat-panel-side"];
    assert.equal(buttons(), null);
    r.pages.a.screens = [];
    r.pages.a.place.claim("link", "trouble");
    assert.equal(buttons(), null);
    r.pages.a.place.claim("link", null);
    assert.equal(buttons().kids.length, 2);
});

test("a guest with an older page is not said to have ordered nothing", async () => {
    const r = room("a");
    r.pages.a.stop();
    await r.red();
    assert.equal(r.host(), "Red flag. Ari is choosing tyres. Restart when they're ready.");
});

test("a word the room did not take is said again, but not at every look", async () => {
    const r = room("a");
    r.refuse = true;
    await r.red();
    assert.ok(r.sent.length >= 1 && r.sent.length <= 2, String(r.sent.length));
    r.refuse = false;
    await r.run();
    assert.equal(r.pages.a.text(), ORDER);
    assert.equal(new Set(r.sent.filter((s) => s.topic === "racecontrol.fia").map((s) => s.body.red_flag.id)).size, 1);
});

test("what the pages tell each other fits the room's own checks and never reaches the stewards", async () => {
    const r = room("a");
    await r.red();
    const fia = r.sent.find((s) => s.topic === "racecontrol.fia");
    const report = r.sent.find((s) => s.topic === "racecontrol.report");
    assert.equal(typeof fia.body.text, "string");
    assert.deepEqual([report.body.car, report.body.kind, report.body.lap], [4, "other", 12]);
    assert.ok(Number.isInteger(report.body.id) && report.body.id >= 0);
    let rc = null;
    vm.runInNewContext(fs.readFileSync(path.join(root, "racecontrol.js"), "utf8"), { define: (_d, f) => { rc = f(); } });
    const desk = rc.mount({}, { host: false, quiet: true });
    desk.receive(report.topic, report.body, "Ari");
    assert.equal(desk.queue().length, 0);
    desk.receive(report.topic, { ...report.body, red_flag: undefined }, "Ari");
    assert.equal(desk.queue().length, 1);
    let race = null;
    vm.runInNewContext(fs.readFileSync(path.join(root, "mp/race.js"), "utf8"), { define: (_d, f) => { race = f({}, {}, {}); } });
    for (const t of [fia, report])
        assert.equal(race.model.topicMessage({ id: 1, from: "Ari", ...t }, true, () => ""), null);
    assert.equal(race.model.openCases([{ id: 1, from: "Ari", ...report }]).length, 0);
});

test("the room's line says a red flag before a pause, and after a refused order", () => {
    let main = null;
    vm.runInNewContext(fs.readFileSync(path.join(root, "main.js"), "utf8"), { define: (_d, f) => { main = f({}, {}, {}, {}); }, setTimeout, clearTimeout });
    const now = Date.now();
    const live = { me: "a", members: [{ id: "h", host: true, name: "Hana" }, { id: "a", name: "Ari" }], race: { session: "Race", paused: { by: "h" }, frames_stale: true } };
    assert.equal(main.lineText(live, [], now, null, ORDER), ORDER);
    assert.equal(main.lineText(live, [{ kind: "order_refused", text: "No.", at: now / 1000 }], now, null, ORDER), "No.");
    assert.notEqual(main.lineText(live, [], now, null, null), ORDER);
});

test("a guest's pit screen opens by itself for each car that waits for an order, once and one after the other", async () => {
    const r = room("a");
    await r.run();
    const a = r.pages.a;
    assert.deepEqual(a.went, []);
    await r.red();
    assert.deepEqual(a.went, [[3, 1]]);
    await r.run(20000);
    assert.equal(a.went.length, 1, "the second waits until the first is closed");
    r.order("a", 4);
    a.at = 2;
    await r.run();
    assert.deepEqual(a.went, [[3, 1], [3, 2]]);
    a.at = 2;
    await r.run(20000);
    assert.equal(a.went.length, 2, "closed without an order it stays closed");
    assert.deepEqual(r.pages.h.went, [], "the host's own game does that itself");
});

test("no pit screen for a car with a stop ordered, over the chat or from another screen, and again at the next red flag", async () => {
    const r = room("a");
    await r.run();
    const a = r.pages.a;
    a.at = 7;
    await r.red();
    assert.deepEqual(a.went, []);
    a.at = 2;
    a.screens = ["mp-chat-panel"];
    await r.run();
    assert.deepEqual(a.went, []);
    a.screens = [];
    r.order("a", 4);
    await r.run();
    assert.deepEqual(a.went, [[3, 2]]);
    a.at = 2;
    r.pages.h.session.redFlag = false;
    r.time += 600;
    await r.run();
    await r.red();
    assert.deepEqual(a.went, [[3, 2], [3, 1]]);
});

test("no pit screen opens under one of the game's menus or questions", async () => {
    const r = room("a");
    await r.run();
    const a = r.pages.a;
    a.layers.push(layer(10));
    await r.red();
    assert.deepEqual(a.went, []);
    assert.deepEqual(a.traced, ["pit screen not opened: a menu, dialog or help page of the game is up: layer with no class, priority 10"]);
    a.layers.pop();
    await r.run();
    assert.deepEqual(a.went, [[3, 1]]);
    assert.deepEqual(a.traced.slice(1), ["pit screen opened for car 4"]);
});

test("the tutorial's empty layer keeps no pit screen back, and one that speaks does", async () => {
    const r = room("a");
    await r.run();
    const a = r.pages.a;
    a.layers = [layer(9, "TutorialComms_root")];
    await r.red();
    assert.deepEqual(a.went, []);
    a.layers = [layer(9)];
    await r.run();
    assert.deepEqual(a.went, [[3, 1]]);
});

test("the layer the sim speed sign leaves after a pause keeps no pit screen back", async () => {
    const r = room("a");
    await r.run();
    const a = r.pages.a;
    a.layers = [speedSign()];
    await r.red();
    assert.deepEqual(a.went, [[3, 1]]);
    assert.deepEqual(a.traced, ["pit screen opened for car 4"]);
});

test("what blocks the pit screen is named in the trace once, past the speed sign", async () => {
    const r = room("a");
    await r.run();
    const a = r.pages.a;
    const own = (className) => ({ className });
    const popup = { className: "Layer_root ", getAttribute: () => null, getElementsByClassName: () => [], children: [own("Layer_background "), own("DropDown_menu")] };
    a.layers = [speedSign(), popup];
    await r.red();
    await r.run();
    await r.run();
    assert.deepEqual(a.went, []);
    assert.deepEqual(a.traced, ["pit screen not opened: a menu, dialog or help page of the game is up: layer DropDown_menu, priority none"]);
});

test("a pit screen the game refuses is asked for again, and counts once it is there", async () => {
    const r = room("a");
    await r.run();
    const a = r.pages.a;
    a.refuses = true;
    await r.red();
    assert.ok(a.went.length > 1, "asked again");
    a.refuses = false;
    await r.run();
    assert.equal(a.at, 3);
    const asked = a.went.length;
    a.at = 2;
    r.order("a", 4);
    await r.run();
    assert.deepEqual(a.went.slice(asked), [[3, 2]], "the first car's screen is not opened a second time");
});

test("a game that never switches is asked five times for each car and then left alone", async () => {
    const r = room("a");
    await r.run();
    const a = r.pages.a;
    a.refuses = true;
    await r.red();
    await r.run(60000);
    assert.deepEqual(a.went, [...Array(5).fill([3, 1]), ...Array(5).fill([3, 2])]);
    assert.deepEqual(a.traced, [
        "pit screen not opened for car 4: the game didn't switch to it in 5 tries",
        "pit screen not opened for car 5: the game didn't switch to it in 5 tries",
    ]);
    a.refuses = false;
    a.at = 3;
    await r.run();
    assert.equal(a.traced.length, 2, "one the player opens is not taken for the page's");
});

test("a pit screen that opened by itself pauses nobody, though the guest's own game knows of no red flag", async () => {
    const r = room("a");
    await r.run();
    const a = r.pages.a;
    let pauses = null, heard = null, room_ = { on: false, by: "", at: 1 };
    const asked = [];
    vm.runInNewContext(fs.readFileSync(path.join(root, "mp/pause.js"), "utf8"), { define: (_d, f) => { pauses = f(a.redflag, { create: () => ({ wrap() {}, watchScreen() {}, remove() {} }) }); } });
    const layer = (value) => heard({ command: "pause", args: { value, layer: 8 } });
    // As the game does it: the screen holds the session as it comes, and lets go as it closes.
    const set = a.nav.set;
    a.nav.set = (...args) => { set(...args); layer(true); };
    r.pages.a.stop();
    a.polls.clear();
    const state = () => ({ link: { state: "live" }, live: { ...a.live, race: { ...a.live.race, stands: true, pause: room_ } }, topics: a.topics });
    const std = {
        screen: { view: "RaceWeekend" }, race: { session: a.session, cars: a.cars }, after: () => ({ remove() {} }), log: { warn() {} },
        native: { on: (_n, f) => { heard = f; return () => {}; } },
        events: { on: (_n, f) => { a.polls.add(f); return { remove() {} }; } },
        game: { data: { get: ([, car]) => ({ PlayerCar1: 4, PlayerCar2: 5 })[car] }, require: async (id) => (/RaceWeekend(Navigation|Screens)$/.test(id) ? { ...a.nav, ScreenID: { Race: 2, PitOptions: 3 } } : { SimPauseChange() {} }) },
    };
    a.redflag.mount(std, { get: state }, { topic: async () => ({ ok: true }) });
    pauses.mount(std, { get: state, watch: () => () => {} }, { pause: async (x) => { asked.push(plain(x)); return { ok: true }; } });
    const close = () => { a.at = 2; layer(false); };
    await r.red();
    assert.equal(a.session.redFlag, false);
    assert.deepEqual([a.went, asked], [[[3, 1]], []]);
    close();
    await r.run();
    assert.deepEqual([a.went, asked], [[[3, 1], [3, 2]], []], "nor does the second car's");
    close();
    a.at = 3;
    layer(true);
    assert.deepEqual(asked, [{ on: true, why: "setup" }], "one the player opens is the set-up screen it always was");
});

test("no pit screen opens by itself where it would stop the guest's own picture", async () => {
    const r = room("a");
    r.pages.a.live.race.stands = false;
    await r.run();
    await r.red();
    assert.deepEqual(r.pages.a.went, []);
    assert.equal(r.pages.a.text(), ORDER, "the line still asks for the order");
});
