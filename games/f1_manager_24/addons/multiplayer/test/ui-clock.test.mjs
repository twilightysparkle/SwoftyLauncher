import assert from "node:assert/strict";
import fs from "node:fs";
import test from "node:test";
import vm from "node:vm";
import { clockIn } from "./clock-module.mjs";

// The game's script engine in Melbourne in December: ten hours ahead of UTC, without daylight saving.
class GameDate extends Date {
    getFullYear() { return new Date(this.getTime() + 36e6).getUTCFullYear(); }
    getMonth() { return new Date(this.getTime() + 36e6).getUTCMonth(); }
    getDate() { return new Date(this.getTime() + 36e6).getUTCDate(); }
    getHours() { return new Date(this.getTime() + 36e6).getUTCHours(); }
    getMinutes() { return new Date(this.getTime() + 36e6).getUTCMinutes(); }
}
const Clock = clockIn({ Date: GameDate });
const SENT = 1798008598000;
const plain = (x) => JSON.parse(JSON.stringify(x));

test("the launcher's offset gives the time the computer shows, where the engine is an hour behind", () => {
    assert.equal(Clock.read(SENT, null).time, "16:49");
    assert.deepEqual(plain(Clock.read(SENT, 660)), { date: 23, month: 11, day: "2026-11-23", time: "17:49" });
    assert.equal(Clock.read(SENT, 0).time, "06:49");
    assert.equal(Clock.read(SENT, -210).time, "03:19", "half hours too");
});

test("the day turns over at the computer's midnight", () => {
    const at = Date.UTC(2026, 11, 31, 13, 30);
    assert.deepEqual(plain(Clock.read(at, 660)), { date: 1, month: 0, day: "2027-0-1", time: "00:30" });
    assert.equal(Clock.read(at, null).day, "2026-11-31");
});

test("the SWOFTY menu doesn't list the offset", () => {
    let rows = null;
    const read = (file) => fs.readFileSync(new URL(file, import.meta.url), "utf8");
    vm.runInNewContext(read("../../../core/lib/options.js"), { define: (_d, f) => { f(null, rows = {}); } });
    const records = JSON.parse(read("../registry/multiplayer.json"));
    const defs = (records.records || records).filter((r) => r.registry === "option");
    const listed = rows.forMenu(defs, { chat_send: true, utc_offset: 660 }).map((r) => r.key);
    assert.ok(listed.includes("chat_send"));
    assert.ok(!listed.includes("utc_offset"));
});

test("an older launcher, or a value that is no offset, leaves the engine's own clock", () => {
    for (const value of [undefined, null, "", "660", NaN, 100000])
        assert.equal(Clock.offset({ option: (_k, d) => (value === undefined ? d : value) }), null);
    assert.equal(Clock.offset({}), null);
    assert.equal(Clock.offset({ option: (k) => (k === "utc_offset" ? 660 : null) }), 660);
});
