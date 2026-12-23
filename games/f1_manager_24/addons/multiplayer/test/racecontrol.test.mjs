import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const source = fs.readFileSync(path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer/racecontrol.js"), "utf8");

function module() {
    let factory = null;
    vm.runInNewContext(source, { define: (_deps, f) => { factory = f; } });
    return factory();
}

const rc = module();
const plain = (x) => JSON.parse(JSON.stringify(x));

test("a report needs two different cars, a reason and a moment", () => {
    assert.deepEqual(plain(rc.checkReport({ car: 2, other: 5, kind: "contact", simSecond: 812.4 })), []);
    assert.equal(rc.checkReport({ car: 2, other: 2, kind: "contact", simSecond: 1 }).length, 1);
    assert.ok(rc.checkReport({ car: 2, other: 5, simSecond: 1 }).some((p) => /reason/.test(p)));
    assert.ok(rc.checkReport({ car: 2, other: 5, kind: "contact", simSecond: -1 }).some((p) => /moment/.test(p)));
});

test("a report body uses the engine's field names and drops an empty text", () => {
    const body = rc.reportBody(7, { car: 2, other: 5, kind: "unsafe", lap: 12, simSecond: 845.5, text: "" });
    assert.deepEqual(plain(body), { id: 7, car: 2, lap: 12, sim_second: 845.5, kind: "unsafe" });
});

test("a time penalty carries seconds, clamped to 1..300, and other decisions carry none", () => {
    assert.equal(rc.decisionBody(7, 2, "time_penalty", 999, "").seconds, 300);
    assert.equal(rc.decisionBody(7, 2, "time_penalty", 0, "").seconds, 1);
    assert.equal("seconds" in rc.decisionBody(null, 2, "warning", 5, ""), false);
});

test("the queue keeps each report once per sender and counts pending and decided", () => {
    const r = { id: 7, sender: 3, car: 2, other_car: 5, kind: "contact", sim_second: 10, lap: 1 };
    let q = rc.queueAdd([], r);
    q = rc.queueAdd(q, r);
    assert.equal(q.length, 1);
    q = rc.queueAdd(q, { ...r, sender: 4 });
    assert.equal(q.length, 2);
    q = rc.queueDecide(q, { id: 7, sender: 3 }, { decision: "warning" });
    assert.deepEqual(plain(rc.queueCounts(q)), { pending: 1, decided: 1 });
});

test("the replay starts a few seconds before the moment and runs a little after", () => {
    assert.deepEqual(plain(rc.replayPlan({ simSecond: 100 })), { from: 94, to: 103, overhead: true });
    assert.equal(rc.replayPlan({ simSecond: 2 }).from, 0);
});

test("the decision and FIA texts name the driver", () => {
    assert.equal(rc.decisionText({ decision: "drive_through" }, "Lewis"), "Lewis: drive-through penalty.");
    assert.equal(rc.fiaTextFor("Safety car", [4, 9]).text, "Car 4, 9: Safety car");
});

test("the panel falls back to no-op when the notification API is missing", () => {
    const api = rc.mount({}, { host: false });
    assert.deepEqual(plain(api.counts()), { pending: 0, decided: 0 });
    api.receive(rc.TOPICS.fia, { text: "Safety car" }, 1);
});

test("a decision names the race and driver it rules on, and the entry list is read from the room", async () => {
    const sent = [];
    const reads = [];
    const panel = rc.mount({}, {
        host: false,
        send: (topic, body) => { sent.push({ topic, body }); return Promise.resolve(null); },
        read: (name, body) => { reads.push(name); return Promise.resolve({ race: 3, entries: [{ driver: 101, name: "Max Vale", team: 1, seat: 1, car: 1 }] }); },
    });
    const list = await panel.entrants();
    assert.deepEqual(reads, ["racecontrol.entrants"]);
    assert.equal(list.race, 3);
    assert.equal(panel.cachedEntrants().entries[0].name, "Max Vale");
    panel.receive("racecontrol.report", { id: 4, car: 1, other_car: 2, lap: 9, kind: "track_limits", sim_second: 300 }, "ari");
    for (const penalty of ["time_penalty", "drive_through", "stop_go", "position_drop", "disqualified"])
        assert.match((await panel.decide({ id: 4, sender: "ari" }, penalty, 5, "", { race: 3, driver: 101 })).error, /can't be given/);
    assert.equal(sent.length, 0, "a penalty is never sent");
    assert.equal(panel.counts().pending, 1, "and its report stays open");
    panel.decide({ id: 4, sender: "ari" }, "lap_deleted", 5, "", { race: 3, driver: 101 });
    assert.equal(sent.length, 1);
    assert.equal(sent[0].topic, "racecontrol.decision");
    assert.equal(sent[0].body.race, 3);
    assert.equal(sent[0].body.driver, 101);
    assert.equal(sent[0].body.lap, 5);
});

test("a track-limits strike count from a lap deletion marks the driver's tower row", () => {
    const panel = rc.mount({}, { host: true, send: () => Promise.resolve(null), read: () => Promise.resolve(null) });
    assert.equal(panel.towerMarker(101), null);
    panel.receive("racecontrol.decision", { car: 1, decision: "lap_deleted", race: 2, driver: 101, lap: 4, strikes: 2 }, "Jo");
    assert.equal(panel.towerMarker(101).strikes, 2);
    assert.equal(panel.towerMarker(101).label, "2 track-limits strikes");
    assert.equal(panel.towerMarker(202), null);
});
