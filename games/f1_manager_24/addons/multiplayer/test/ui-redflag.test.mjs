import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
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
        const page = { id, topics: [], polls: new Set(), engine: {}, screens: [], orders: [] };
        let module = null;
        const document = { querySelector: (what) => (page.screens.some((s) => what.includes(s)) ? {} : null) };
        vm.runInNewContext(fs.readFileSync(path.join(root, "mp/redflag.js"), "utf8"), { define: (_d, f) => { module = f(page.place = placeIn({ document })); }, Date: FakeDate, document });
        const mine = r.members.find((m) => m.id === id);
        page.session = { inSession: true, kind: "race", stageName: "Race", lap: 12, redFlag: false, raceTime: r.time };
        page.cars = CARS.map(([carId, teamId, lastName]) => ({ carId, teamId, isPlayer: teamId === mine.team, finished: false, status: "running", driver: { lastName } }));
        const std = {
            screen: { view: "RaceWeekend" },
            race: { session: page.session, cars: page.cars },
            events: { on: (_n, f) => { page.polls.add(f); return { remove: () => page.polls.delete(f) }; } },
            h: (type, props, ...kids) => ({ type, props, kids: kids.flat() }),
            ui: { mount: (slot, part) => { page.slot = slot; page.part = part; return { remove: () => { page.part = null; } }; } },
            game: { require: async () => ({ SimpleButton: "game's button", getInputMethod: () => page.input || "MouseAndKeyboard" }), engine: { on: (name, f) => { page.engine[name] = f; return { remove: () => delete page.engine[name] }; } } },
        };
        page.live = { me: id, members: r.members, race: { session: "Race", orders: page.orders } };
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
    r.pages.a.screens = ["mp-chat-panel"];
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
