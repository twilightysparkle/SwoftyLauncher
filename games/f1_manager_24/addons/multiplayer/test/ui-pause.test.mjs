import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";

const root = path.join(path.dirname(fileURLToPath(import.meta.url)), "../ui/swofty/addons/swofty.f1m-multiplayer");
const load = (file) => {
    let made = null;
    vm.runInNewContext(fs.readFileSync(path.join(root, file), "utf8"), { define: (_d, f) => { made = f(); }, Promise, setTimeout, clearTimeout });
    return made;
};
const settle = () => new Promise(setImmediate);
const plain = (x) => JSON.parse(JSON.stringify(x));

const pause = (on, by = "", at = 1) => ({ on, by, who: by && { a: "Hana", b: "Ari" }[by], at });

function rig({ me = "b", room = pause(false), refuses = false, spectator = false } = {}) {
    const Pause = load("mp/pause.js");
    const state = {
        link: { state: "live" },
        live: { me, members: [{ id: "a", host: true, name: "Hana" }, { id: "b", name: "Ari", spectator }], race: { session: "race", pause: room } },
    };
    const watches = [];
    const heard = [];
    const timers = [];
    const game = [];
    const sent = [];
    const command = (value, layer) => heard.slice().forEach((f) => f({ car: null, command: "pause", args: { value, layer } }));
    const std = {
        screen: { view: "RaceWeekend" },
        log: { warn() {} },
        native: { on: (_n, f) => { heard.push(f); return () => heard.splice(heard.indexOf(f), 1); } },
        after: (_ms, f) => { const t = { f, remove() { timers.splice(timers.indexOf(t) >>> 0, 1); } }; timers.push(t); return t; },
        game: { require: async () => ({ SimPauseChange: (on, layer) => { game.push(on); command(on, layer); } }) },
    };
    const store = {
        get: () => state,
        watch: (select, fn) => {
            const w = { select, fn, last: select(state) };
            watches.push(w);
            return () => watches.splice(watches.indexOf(w), 1);
        },
    };
    const act = { pause: async (a) => { sent.push(plain(a)); return { ok: !refuses }; } };
    const stop = Pause.mount(std, store, act);
    return {
        Pause, state, game, sent, stop, command,
        change: (f) => {
            f(state);
            watches.slice().forEach((w) => { const now = w.select(state); if (now !== w.last) { w.last = now; w.fn(now); } });
        },
        late: () => timers.slice().forEach((t) => t.f()),
        open: () => [watches.length, heard.length, timers.length],
    };
}

test("a guest's own button is an order, and the room's answer is not pressed again", async () => {
    const r = rig();
    await settle();
    assert.deepEqual(r.sent, [], "only the host's page says that it follows");
    r.command(true, 2);
    assert.deepEqual(r.sent, [{ on: true }]);
    r.change((s) => { s.live.race.pause = pause(true, "b", 2); });
    r.late();
    assert.deepEqual(r.game, []);
    r.command(false, 2);
    assert.deepEqual(r.sent, [{ on: true }, { on: false }]);
});

test("a pause the game makes by itself, for a menu, a message or a loading screen, is never one of the room", async () => {
    for (const me of ["a", "b"]) {
        const r = rig({ me });
        await settle();
        r.sent.length = 0;
        // GameTypes.js PauseLayer: every one but UserPause (2), which only the player's button and key send.
        for (let layer = 0; layer < 20; layer++)
            if (layer !== 2)
                for (const on of [true, false]) r.command(on, layer);
        r.command(true, null);
        assert.deepEqual([r.sent, r.game], [[], []]);
    }
});

test("a host's game that stands still by itself presses nothing in the guest's", async () => {
    const r = rig();
    await settle();
    r.change((s) => { s.live.race.paused = { by: "a" }; });
    r.change((s) => { s.live.race.paused = null; });
    assert.deepEqual([r.sent, r.game], [[], []]);
});

test("another player's pause and resume are pressed here without an order of their own", async () => {
    for (const me of ["a", "b"]) {
        const r = rig({ me });
        await settle();
        r.sent.length = 0;
        const other = me === "a" ? "b" : "a";
        r.change((s) => { s.live.race.pause = pause(true, other, 2); });
        r.change((s) => { s.live.race.pause = pause(false, other, 3); });
        assert.deepEqual(r.game, [true, false]);
        assert.deepEqual(r.sent, []);
    }
});

test("a press the host did not take is put right here, and the player reads why", async () => {
    for (const refuses of [false, true]) {
        const r = rig({ refuses });
        await settle();
        r.command(true, 2);
        await settle();
        if (!refuses) {
            assert.deepEqual(r.game, [], "it waits for the answer");
            r.late();
        }
        assert.deepEqual(r.game, [false]);
        assert.match(r.Pause.note(Date.now()), /still running/);
        assert.equal(r.Pause.note(Date.now() + 60000), null);
        assert.equal(r.open()[2], 0);
    }
});

test("a resume right after the pause waits for the room without pausing again", async () => {
    const r = rig();
    await settle();
    r.command(true, 2);
    r.command(false, 2);
    r.change((s) => { s.live.race.pause = pause(true, "b", 2); });
    assert.deepEqual([r.game, r.Pause.note(Date.now())], [[], null]);
    r.change((s) => { s.live.race.pause = pause(false, "b", 3); });
    r.late();
    assert.deepEqual([r.game, r.Pause.note(Date.now()), r.open()[2]], [[], null, 0]);
});

test("both at the same moment: the room's word counts at once", async () => {
    const r = rig({ room: pause(true, "b", 2) });
    await settle();
    r.command(false, 2);
    r.change((s) => { s.live.race.pause = pause(false, "a", 3); });
    assert.deepEqual(r.game, [true]);
    r.command(true, 2);
    r.change((s) => { s.live.race.pause = pause(false, "a", 4); });
    assert.deepEqual(r.game, [true, false]);
});

test("a room pause does not outlive the host, the session or the page", async () => {
    const ends = {
        host: (s) => { s.live.host_left = true; },
        session: (s) => { s.live.race.session = null; },
        room: (s) => { s.live = null; },
        connection: (s) => { s.link.state = "down"; },
        launcher: (s) => { s.error = "the launcher does not answer"; },
        page: null,
    };
    for (const [name, end] of Object.entries(ends)) {
        const r = rig({ room: pause(true, "a", 2) });
        await settle();
        assert.deepEqual(r.game, [true]);
        if (end) r.change(end);
        else r.stop();
        assert.deepEqual(r.game, [true, false], name);
        r.stop();
        assert.deepEqual(r.open(), [0, 0, 0]);
        assert.deepEqual(r.sent, []);
    }
});

test("a player whose launcher is gone can go on with their own game", async () => {
    const r = rig({ room: pause(true, "b", 2) });
    await settle();
    r.change((s) => { s.error = "the launcher does not answer"; });
    r.command(true, 2);
    r.command(false, 2);
    r.late();
    assert.deepEqual([r.game, r.sent], [[true, false], []]);
});

test("an older room leaves the game's own button alone", async () => {
    const r = rig({ room: null });
    await settle();
    r.command(true, 2);
    r.late();
    r.change((s) => { s.live.race.session = null; });
    r.stop();
    assert.deepEqual([r.sent, r.game], [[], []]);
    assert.equal(r.Pause.can(), false);
});

test("a spectator's button stops only their own picture", async () => {
    const r = rig({ spectator: true });
    await settle();
    r.command(true, 2);
    assert.deepEqual(r.sent, []);
    assert.equal(r.Pause.can(), false);
});

test("the host's page says that it follows, again after the connection came back", async () => {
    const r = rig({ me: "a", room: null });
    await settle();
    assert.deepEqual(r.sent, [{}]);
    r.change((s) => { s.live.race.pause = pause(false); });
    r.change((s) => { s.link.state = "down"; });
    r.change((s) => { s.link.state = "live"; });
    assert.ok(r.sent.length >= 3 && r.sent.every((x) => !("on" in x)));
});

test("the page's own button presses the game's", async () => {
    const r = rig();
    await settle();
    assert.equal(r.Pause.can(), true);
    r.Pause.press(true);
    assert.deepEqual([r.game, r.sent], [[true], [{ on: true }]]);
});

test("the line in the race says who paused, what was refused, and that nothing comes", () => {
    const { lineText, pausedBy } = load("main.js");
    const now = 1_000_000_000_000;
    const at = now / 1000 - 2;
    const live = (race, me = "b") => ({ me, members: [{ id: "a", name: "Hana", host: true }, { id: "b", name: "Ari" }], race: { session: "race", ...race } });
    const both = live({ pause: pause(true, "b"), paused: { by: "b" } });
    assert.equal(lineText(both, [], now), "You paused the session");
    assert.equal(lineText({ ...both, me: "a" }, [], now), "Ari paused the session");
    const old = live({ pause: null, paused: { by: "a" } });
    assert.equal(lineText(old, [], now), "Hana's game is paused");
    assert.equal(pausedBy({ ...old, me: "a" }), null, "the host's own menu");
    const refused = { id: 1, kind: "order_refused", text: "The host's game refused your pit order.", at };
    assert.equal(lineText(both, [refused], now), refused.text);
    assert.equal(lineText(both, [{ ...refused, at: at - 60 }], now), "You paused the session");
    assert.equal(lineText(live({}), [{ ...refused, kind: "chat" }], now), null);
    assert.equal(lineText(live({}), [{ ...refused, kind: "race", text: "Ari resumed the session" }], now), "Ari resumed the session");
    for (const text of ["Hana paused the session", "The host's game is paused."])
        assert.equal(lineText(live({}), [{ ...refused, kind: "race", text }], now), null, "not after it went on");
    assert.match(lineText(live({ frames_stale: true }), [{ ...refused, kind: "stuck" }], now), /connection may have dropped/);
    assert.equal(lineText(live({}), [], now, "The session is still running."), "The session is still running.");
    assert.equal(lineText({ ...both, race: { ...both.race, session: null } }, [refused], now), null, "only during a session");
});

test("a long name is cut, so the line keeps to one row", () => {
    const { lineText } = load("main.js");
    const long = "W".repeat(60);
    const live = (race) => ({ me: "a", members: [{ id: "a", name: "Hana", host: true }, { id: "b", name: long }], race: { session: "race", ...race } });
    const cut = "W".repeat(17) + "...";
    assert.equal(lineText(live({ pause: { ...pause(true, "b"), who: long }, paused: { by: "b" } }), [], 0), cut + " paused the session");
    const now = 1_000_000_000_000;
    assert.equal(lineText(live({}), [{ id: 1, kind: "race", text: long + " resumed the session", at: now / 1000 }], now), cut + " resumed the session");
    const low = live({});
    low.members[1].name = "w".repeat(60);
    assert.equal(lineText(low, [{ id: 1, kind: "race", text: "W" + "w".repeat(59) + " resumed the session.", at: now / 1000 }], now), "W" + "w".repeat(16) + "... resumed the session.");
    assert.equal(lineText(live({ pause: { ...pause(true, "b"), who: "x".repeat(20) }, paused: { by: "b" } }), [], 0), "x".repeat(20) + " paused the session");
});
