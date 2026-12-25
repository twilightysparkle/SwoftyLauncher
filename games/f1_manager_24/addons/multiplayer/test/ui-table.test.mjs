// The host's result in a guest's own results pages, with the real native.js, finish.js and table.js. The components read and
// draw what the game's own do (PostPracticeItem, PostQualifyingItem, PostRaceResultItem, FastestPracticeDriver).
import assert from "node:assert/strict";
import fs from "node:fs";
import test from "node:test";
import vm from "node:vm";
import { focusable, nativeModule } from "./native-module.mjs";
import { placeIn } from "./place-module.mjs";
import { tableModule } from "./table-module.mjs";

const source = fs.readFileSync(new URL("../ui/swofty/addons/swofty.f1m-multiplayer/mp/finish.js", import.meta.url), "utf8");
const h = (type, props, ...kids) => ({ nodeName: type, attributes: props || {}, children: kids.flat(9).filter((k) => k !== null && k !== undefined && k !== false) });
const settle = async () => { for (let i = 0; i < 4; i++) await new Promise(setImmediate); };
const plain = (v) => JSON.parse(JSON.stringify(v));
const TYRES = "HMSIW";
// The game's own way to write a time: thousandths of 999.
const ms = (s) => String(Math.round((s % 1) * 999)).padStart(3, "0");
const lap = (s) => Math.trunc(s / 60) + ":" + String(Math.trunc(s % 60)).padStart(2, "0") + "." + ms(s);
const gap = (s) => "+" + Math.trunc(s) + "." + ms(s);

// Practice 1 at Bahrain on 24 December 2026, the host's screen: driver, best lap, gap, tyre, laps.
const BAHRAIN = [["VER", 0, "S", 27], ["PER", 0.266, "H", 28], ["LEC", 0.839, "S", 24], ["NOR", 1.724, "S", 24], ["HUL", 1.929, "H", 19],
    ["MAG", 1.944, "H", 19], ["RUS", 2.122, "S", 16], ["DRU", 2.311, "S", 24], ["ALB", 2.562, "S", 22], ["ALO", 2.596, "S", 21]];
const CODES = BAHRAIN.map((r) => r[0]);
const idOf = (code) => 100 + CODES.indexOf(code);
const teamOf = (id) => 1 + Math.floor((id - 100) / 2);
const of999 = (s) => Math.trunc(s) + (s % 1) * 1000 / 999;
const LEAD = of999(92.744);
const DRIVERS = Object.fromEntries(CODES.map((code) => [idOf(code), { driverFullName: code, driverFirstName: "First", driverLastName: code, teamID: teamOf(idOf(code)), staffID: idOf(code) }]));
const P1 = ["RaceSim", "PostRace", "PracticeStandings", "P1"], Q = ["RaceSim", "PostRace", "QualifyingStandings", "Standings"], RACE = ["RaceSim", "PostRace", "PostRaceStandings"];
const hostPractice = () => BAHRAIN.map(([code, g, tyre, laps], i) => ({ driverID: idOf(code), position: i, gridPenalty: 0, bestLapTime: LEAD + of999(g), bestLapTyre: TYRES.indexOf(tyre), timeDeltaFromLead: of999(g), lapCount: laps }));
// What the guest had: every car, another order, no lap, value 0 for the tyre.
const guestPractice = () => ["LEC", "VER", "PER", "HUL", "NOR", "MAG", "DRU", "RUS", "ALO", "ALB"].map((code, i) => ({ driverID: idOf(code), position: i, gridPenalty: 0, bestLapTime: 0, bestLapTyre: 0, timeDeltaFromLead: 0, lapCount: 0 }));

const people = [{ id: "h", name: "Swofty", host: true, team: 1, connected: true }, { id: "a", name: "Ashton", team: 2, connected: true }];

async function game(me, screen, stage, tables, more) {
    const w = { timers: [], sent: [], store: { ...tables }, now: 0 };
    const get = (at, prop) => (at[0] === "Weekend" ? stage : at[0] === "DriverData" ? DRIVERS[at[1]]?.[prop] : w.store[at.slice(0, -1).join("/")]?.[at.at(-1)]?.[prop]);
    const cell = (name, ...kids) => h("div", { className: name }, kids);
    class Practice {
        constructor(p) { this.props = p; const v = (n) => get(p.context, n) ?? 0; this.state = { position: v("position") + 1, driverFullName: get(["DriverData", v("driverID")], "driverFullName") ?? "?", bestLapTime: v("bestLapTime"), bestLapTyre: v("bestLapTyre"), timeDeltaFromLead: v("timeDeltaFromLead"), lapCount: v("lapCount"), teamID: 0, gridPenalty: 0 }; }
        render(p, s) {
            return cell("PostPracticeItem_root " + p.modifiers, cell("pos", s.position), cell("driver", s.driverFullName), cell("best", cell("PostPracticeItem_bestValue", s.lapCount > 0 && s.bestLapTime > 0 ? lap(s.bestLapTime) : "-"), cell("PostPracticeItem_tyre", h("icon", null, TYRES[s.bestLapTyre]))),
                cell("PostPracticeItem_cell gap", s.position === 1 ? "-" : gap(Math.max(s.timeDeltaFromLead, 0))), cell("PostPracticeItem_cell laps", s.lapCount));
        }
    }
    class Qualifying {
        constructor(p) { this.props = p; const v = (n) => get(p.context, n) ?? 0; this.state = { position: v("position") + 1, driverFullName: get(["DriverData", v("driverID")], "driverFullName") ?? "?", q1FastestLap: v("q1FastestLap"), q2FastestLap: v("q2FastestLap"), q3FastestLap: v("q3FastestLap"), lapCount: v("lapCount") }; }
        render(p, s) {
            const t = (v, on) => (on && v > 0 ? lap(v) : "-");
            return cell("PostQualifyingItem_root " + p.modifiers, s.position, s.driverFullName, t(s.q1FastestLap, true), t(s.q2FastestLap, p.eliminationStatus !== 1), t(s.q3FastestLap, p.eliminationStatus === 0),
                cell("PostQualifyingItem_cell laps", cell("PostQualifyingItem_redShading"), s.lapCount));
        }
    }
    class Race {
        constructor(p) { this.props = p; const v = (n) => get(p.context, n) ?? 0; this.state = { racePosition: v("racePosition"), driverFullName: get(["DriverData", v("driverID")], "driverFullName") ?? "?", bestLapTime: v("bestLapTime"), lapCount: v("lapCount"), totalRaceTime: v("totalRaceTime"), timeInterval: v("timeDeltaFromLead"), pointGain: v("pointGain"), positionChange: v("startingPosition") + 1 - v("racePosition") }; }
        // As the game does, from this.props and this.state.
        get timeContent() {
            const { retired, previousDriverContext, mostLaps } = this.props, { lapCount, totalRaceTime, timeInterval } = this.state;
            return retired ? "OUT" : !previousDriverContext ? "T" + Math.round(totalRaceTime) : lapCount >= mostLaps ? gap(timeInterval) : "+" + (mostLaps - lapCount) + " laps";
        }
        render(p, s) { return cell("PostRaceResultItem_root " + p.modifiers, s.racePosition, s.driverFullName, s.positionChange, s.lapCount > 0 ? lap(s.bestLapTime) : "-", cell("PostRaceResultItem_cell time", this.timeContent), cell("PostRaceResultItem_cell points", s.pointGain > 0 ? s.pointGain : "-")); }
    }
    class Leader {
        constructor(id) { this.props = { context: ["DriverData", String(id)] }; this.state = { driverLastName: DRIVERS[id]?.driverLastName ?? "?", racePosition: 3, staffID: id }; }
        render(_p, s) { return cell("tile", s.driverLastName, s.racePosition, s.staffID); }
    }
    class Quickest {
        constructor(p) { this.props = p; this.state = { driverFullName: "?", teamID: 0 }; }
        render(p, s) { return cell("tile", s.driverFullName, lap(p.lapTime)); }
    }
    class PostRaceTable { constructor(p) { this.props = p; this.state = {}; } render(p) { return h("div", { className: "PostRaceTable_root" }, h("pane", { rootClassName: "PostRaceTable_table" }, p.tableItems)); } }
    const exported = { PostPracticeItem: focusable(Practice, h), PostQualifyingItem: focusable(Qualifying, h), PostRaceResultItem: focusable(Race, h), FastestPracticeDriver: focusable(Leader, h), FastestLapTile: focusable(Quickest, h), PostRaceTable };
    const nav = { at: 1, list: [], get: () => nav.at, onChange: { add: (f) => nav.list.push(f), remove() {} } };
    const poll = [];
    class Component { constructor(p) { this.props = p; this.state = {}; } setState(s) { Object.assign(this.state, s); } }
    const Native = nativeModule();
    const Table = tableModule(Native);
    const std = {
        h, preact: { Component }, screen: { view: "RaceWeekend" }, log: { error: (e) => { w.error = e; }, warn: (...a) => { w.warned = a; } },
        race: { session: { inSession: false, kind: null, state: "finished" }, cars: CODES.map((c, i) => ({ carId: i, driverId: idOf(c), teamId: teamOf(idOf(c)) })), carsFrom: { stage: stage === 10 ? 9 : stage }, driver: (id) => ({ teamId: teamOf(id), code: DRIVERS[id]?.driverFullName }), carOfDriver: () => null },
        game: {
            peek: () => null,
            require: async (id) => {
                if (id.endsWith("RaceWeekendNavigation")) return nav;
                if (id.endsWith("RaceWeekendScreens")) return { ScreenID: { 1: screen } };
                const name = id.split("/").at(-1);
                return exported[name] ? { [name]: exported[name] } : { [name]: class { render() { return h(name); } }, SortButtonDecorative: class { render() { return null; } } };
            },
            data: { get: (at, prop, or) => get(at, prop) ?? or, getMany: (at, props) => Object.fromEntries(props.map((p) => [p, get(at, p)])), children: (at) => Object.keys(w.store[at.join("/")] || {}) },
        },
        events: { on: (_e, f) => { poll.push(f); return { remove() {} }; } }, ui: { mount: () => ({ update() {}, remove() {} }) },
    };
    let changed = null, made = null;
    w.state = (extra) => ({ room: { code: "X" }, live: { me, members: people, race: {}, ...extra } });
    w.at = w.state(more);
    const kit = { h, use: () => () => {}, cls: (...a) => a.filter(Boolean).join(" "), model: { gameText: (t) => t }, teamColour: () => ({}) };
    vm.runInNewContext(source, {
        define: (_d, f) => { made = f(kit, { stop() {}, enter() {}, count() {}, leave: () => Promise.resolve() }, Native, placeIn(), Table); }, Promise, Date: { now: () => w.now },
        setTimeout: (fn, wait) => { w.timers.push({ fn, wait }); return w.timers.length; }, clearTimeout: (i) => { if (i) w.timers[i - 1] = null; },
    });
    w.stop = made.mount(std, { get: () => w.at, watch: (_s, f) => { changed = f; return () => {}; } }, { result: (b) => { w.sent.push(plain(b)); return Promise.resolve({ ok: true }); } });
    w.room = async (extra) => { w.at = w.state(extra); w.now += 1000; changed(); await settle(); };
    w.poll = (wait = 1000) => { w.now += wait; poll.forEach((f) => f()); };
    const words = (n) => {
        if (Array.isArray(n)) return n.map(words).filter(Boolean).join(" ");
        if (n === null || n === undefined || typeof n === "boolean") return "";
        if (typeof n !== "object") return String(n);
        if (typeof n.nodeName !== "function") return words(n.children);
        const Row = [[exported.PostPracticeItem, Practice], [exported.PostQualifyingItem, Qualifying], [exported.PostRaceResultItem, Race]].find(([C]) => C === n.nodeName)?.[1];
        const c = new (Row || n.nodeName)(n.attributes);
        if (c.componentWillMount) c.componentWillMount();
        const out = c.render(c.props, c.state, {});
        if (Row) w.rows.push({ text: words(out), marks: out.attributes.className.split(" ").slice(1) });
        return Row ? "" : words(out);
    };
    // The page as the game builds it: its items from this game's own table, best first.
    w.draw = (type, at, item, props = () => ({})) => {
        w.rows = [];
        const keys = Object.keys(w.store[at.join("/")] || {});
        const items = keys.map((k, i) => h(exported[item], { context: at.concat(k), modifiers: "old highlightedRow", previousDriverContext: i ? at.concat(keys[i - 1]) : undefined, mostLaps: 1, ...props(k) }));
        w.said = words(h(PostRaceTable, { tableType: type, tableItems: items }));
        return w.rows.map((r) => r.text);
    };
    w.practice = () => w.draw(4, P1, "PostPracticeItem");
    w.leader = (id) => { const c = new Leader(id); return words(c.render(c.props, c.state, {})); };
    w.quickest = () => { const c = new Quickest({ lapTime: 1, driverID: 1 }); return words(c.render(c.props, c.state, {})); };
    await settle();
    await settle();
    return w;
}

const practice = (me, rows, more) => game(me, "PostPracticeSummary", 1, { [P1.join("/")]: rows }, more);
const WANTED = BAHRAIN.map(([code, g, tyre, laps], i) => [i + 1, code, lap(LEAD + of999(g)), tyre, i ? gap(of999(g)) : "-", laps].join(" "));

async function hostRows() {
    const host = await practice("h", hostPractice(), { race: { result: { stage: null, rows: [] } } });
    host.poll();
    assert.equal(host.sent.length, 1);
    return { host, result: host.sent[0] };
}

test("the guest's Practice 1 table is the host's, line for line", async () => {
    const { host, result } = await hostRows();
    assert.equal(WANTED[0], "1 VER 1:32.744 S - 27");
    assert.match(WANTED[4], /^5 HUL \S+ H \+1\.929 19$/);
    assert.deepEqual(host.practice(), WANTED);
    const guest = await practice("a", guestPractice(), { race: { result } });
    assert.deepEqual(guest.practice(), WANTED);
    assert.equal(guest.said.replace("Room result", "").trim(), "", "no warning and nothing to wait for");
    assert.equal(guest.leader(idOf("LEC")), "VER 1 100");
    assert.deepEqual(guest.rows.map((r) => r.marks.includes("highlightedRow")), CODES.map((c) => teamOf(idOf(c)) === 2), "the guest's own drivers");
    assert.deepEqual(guest.rows.map((r) => r.marks.includes("bestOfTheRest")), CODES.map((_c, i) => i === 0));
    guest.stop();
    await settle();
    assert.equal(guest.practice()[0], "1 LEC - H - 0", "nothing of it stays in the game");
});

test("with today's module the order, the laps and the gaps are the host's, and what it doesn't send stays open", async () => {
    const order = hostPractice().map((r) => ({ car: r.driverID - 100, team: teamOf(r.driverID), lap: r.bestLapTime }));
    const guest = await practice("a", guestPractice(), { final: { stage: 1, state: "final", order } });
    const wanted = BAHRAIN.map(([code, g], i) => `${i + 1} ${code} ${lap(LEAD + of999(g))} - ${i ? gap(of999(g)) : "-"} -`);
    assert.deepEqual(guest.practice(), wanted);
    assert.equal(guest.leader(idOf("LEC")), "VER 1 100");
    assert.doesNotMatch(guest.said, /counts|Waiting/);
    await guest.room({ final: { stage: 1, state: "final", order: order.map((r, i) => (i === 9 ? { ...r, lap: null } : r)) } });
    assert.equal(guest.practice()[9], "10 ALO - - - -");
});

test("an empty table gives way to a quiet word until the host's result is in, and comes back when none does", async () => {
    const waiting = { final: { stage: 1, state: "waiting" } };
    const { result } = await hostRows();
    const guest = await practice("a", guestPractice(), waiting);
    assert.deepEqual(guest.practice(), []);
    assert.match(guest.said, /^Waiting for the host's result\.$/);
    await guest.room({ race: { result } });
    assert.deepEqual(guest.practice(), WANTED);

    const never = await practice("a", guestPractice(), waiting);
    never.practice();
    const wait = never.timers.filter(Boolean);
    assert.deepEqual(wait.map((t) => t.wait), [45000]);
    wait[0].fn();
    assert.equal(never.practice().length, 10);
    assert.match(never.said, /Not final yet/);
    const none = await practice("a", guestPractice(), { final: { stage: 1, state: "none" } });
    assert.equal(none.practice().length, 10);
    assert.match(none.said, /didn't arrive/);
    const own = await practice("a", hostPractice(), waiting);
    assert.equal(own.practice().length, 10, "a table with laps in it stays");
});

test("one value that can't be right, another session or an unknown driver, and the game's own rows stay", async () => {
    const { result } = await hostRows();
    const bad = {
        "another stage": (r) => { r.stage = 2; }, "no rows": (r) => { r.rows = []; }, "too many": (r) => { r.rows = Array(41).fill(r.rows[0]); }, "a tyre there is not": (r) => { r.rows[3][3] = 5; },
        "half a lap": (r) => { r.rows[3][5] = 1.5; }, "a word": (r) => { r.rows[3][2] = "92"; }, "a missing value": (r) => { r.rows[3].pop(); }, "a driver twice": (r) => { r.rows[3][0] = r.rows[2][0]; },
        "a driver this game lacks": (r) => { r.rows[3][0] = 999; }, "a time out of reach": (r) => { r.rows[3][2] = 1e15; }, "no list": (r) => { r.rows = { length: 1 }; }, "a row that is none": (r) => { r.rows[3] = null; },
    };
    for (const [name, spoil] of Object.entries(bad)) {
        const told = plain(result);
        spoil(told);
        const guest = await practice("a", guestPractice(), { race: { result: told }, final: { stage: 1, state: "none" } });
        assert.equal(guest.practice()[0], "1 LEC - H - 0", name);
        assert.equal(guest.warned, undefined, name);
    }
});

test("a guest that comes back to a page without rows of its own gets the host's", async () => {
    const { result } = await hostRows();
    const guest = await practice("a", [], { race: { result } });
    assert.deepEqual(guest.practice(), WANTED);
});

test("the driver beside the table is the host's too when this game's rows come a moment after the page", async () => {
    const order = hostPractice().map((r) => ({ car: r.driverID - 100, team: teamOf(r.driverID), lap: r.bestLapTime }));
    const guest = await practice("a", [], { final: { stage: 1, state: "final", order } });
    assert.equal(guest.leader(idOf("LEC")), "LEC 3 " + idOf("LEC"));
    guest.store[P1.join("/")] = guestPractice();
    assert.equal(guest.practice()[0], `1 VER ${lap(LEAD)} - - -`);
    assert.equal(guest.leader(idOf("LEC")), "VER 1 100");
});

test("qualifying: each part's lap, who is out, and the fastest of each part", async () => {
    const row = (code, i, q, gone) => ({ driverID: idOf(code), position: i, q1FastestLap: q[0], q2FastestLap: q[1], q3FastestLap: q[2], lapCount: 10 + i, eliminationStatus: gone, retired: gone === 1 });
    const rows = [row("VER", 0, [91, 90.5, 0], 0), row("LEC", 1, [90.8, 90.7, 0], 0), row("PER", 2, [91.2, 91.1, 0], 2), row("ALB", 3, [92, 0, 0], 1)];
    const at = { [Q.join("/")]: rows };
    const host = await game("h", "PostQualifyingSummary", 6, at, { race: { result: { stage: null, rows: [] } } });
    host.poll();
    const mixed = [3, 1, 0, 2].map((i, place) => ({ ...rows[i], position: place, q1FastestLap: 0, q2FastestLap: 0, lapCount: 0, eliminationStatus: 0 }));
    const guest = await game("a", "PostQualifyingSummary", 6, { [Q.join("/")]: mixed }, { race: { result: host.sent[0] } });
    assert.deepEqual(guest.draw(8, Q, "PostQualifyingItem", () => ({ eliminationStatus: 0 })), [`1 VER ${lap(91)} ${lap(90.5)} - 10`, `2 LEC ${lap(90.8)} ${lap(90.7)} - 11`, `3 PER ${lap(91.2)} ${lap(91.1)} - 12`, `4 ALB ${lap(92)} - - 13`]);
    assert.deepEqual(guest.rows.map((r) => r.marks.filter((m) => m !== "old" && m !== "highlightedRow")), [["bestQ2"], ["bestQ1"], ["eliminated", "eliminatedThisRound"], ["eliminated"]]);
    assert.equal(guest.leader(1), "VER 1 100");
});

test("the race: time, gaps, laps down, retired, points and the fastest lap", async () => {
    const row = (code, i, v) => ({ driverID: idOf(code), racePosition: i + 1, startingPosition: i, bestLapTime: 95 - i, lapCount: 57, totalRaceTime: 5400 + i * 5, timeDeltaFromLead: i * 5, pointGain: 25 - i, ...v });
    const rows = [row("VER", 0, { startingPosition: 2 }), row("LEC", 1), row("PER", 2), row("NOR", 3, { lapCount: 56 }), row("ALB", 4, { lapCount: 20, pointGain: 0, bestLapTime: 0 })];
    const standings = { "RaceSim/PostRace/DriverStandings": rows.map((r) => ({ driverID: r.driverID, retiredFromRace: r.driverID === idOf("ALB") })) };
    const host = await game("h", "PostRaceSummary", 10, { [RACE.join("/")]: rows, ...standings }, { race: { result: { stage: null, rows: [] } } });
    host.poll();
    assert.equal(host.sent[0].stage, 9);
    const mixed = rows.slice().reverse().map((r, i) => ({ ...r, racePosition: i + 1, bestLapTime: 0, totalRaceTime: 0, timeDeltaFromLead: 0, pointGain: 0 }));
    const guest = await game("a", "PostRaceSummary", 10, { [RACE.join("/")]: mixed }, { race: { result: host.sent[0] } });
    assert.deepEqual(guest.draw(0, RACE, "PostRaceResultItem"), [`1 VER 2 ${lap(95)} T5400 25`, `2 LEC 0 ${lap(94)} +5.000 24`, `3 PER 0 ${lap(93)} +5.000 23`, `4 NOR 0 ${lap(92)} +1 laps 22`, `5 ALB 0 ${lap(0)} OUT -`]);
    assert.deepEqual(guest.rows.map((r) => r.marks.includes("bestTime")), [false, false, false, true, false]);
    assert.equal(guest.quickest(), `NOR ${lap(92)}`);
    assert.equal(guest.leader(1), "VER 1 100");

    const order = rows.map((r) => ({ car: r.driverID - 100, team: teamOf(r.driverID), lap: r.bestLapTime || null }));
    const older = await game("a", "PostRaceSummary", 10, { [RACE.join("/")]: mixed }, { final: { stage: 9, state: "final", order } });
    assert.deepEqual(older.draw(0, RACE, "PostRaceResultItem"), [`1 VER 2 ${lap(95)} - -`, `2 LEC 0 ${lap(94)} - -`, `3 PER 0 ${lap(93)} - -`, `4 NOR 0 ${lap(92)} - -`, "5 ALB 0 - - -"]);
    assert.doesNotMatch(older.said, /counts/);
    const never = await game("a", "PostRaceSummary", 10, { [RACE.join("/")]: mixed.map((r) => ({ ...r, lapCount: 0 })) }, { final: { stage: 9, state: "final", order } });
    assert.deepEqual(never.draw(0, RACE, "PostRaceResultItem"), [`1 VER 2 ${lap(95)} - -`, `2 LEC 0 ${lap(94)} - -`, `3 PER 0 ${lap(93)} - -`, `4 NOR 0 ${lap(92)} - -`, "5 ALB 0 - - -"], "a game that drove none of it shows the laps too");
});

test("the host's page sends its rows once, again to a room that lost them, and nothing to an older room", async () => {
    const { host, result } = await hostRows();
    host.poll();
    assert.equal(host.sent.length, 1, "the answer may still be on its way");
    await host.room({ race: { result } });
    host.poll(9000);
    assert.equal(host.sent.length, 1);
    await host.room({ race: { result: { stage: null, rows: [] } } });
    host.poll();
    assert.equal(host.sent.length, 2);
    const older = await practice("h", hostPractice(), {});
    older.poll();
    assert.equal(older.sent.length, 0);
    const guest = await practice("a", guestPractice(), { race: { result: { stage: null, rows: [] } } });
    guest.poll();
    assert.equal(guest.sent.length, 0);
});
