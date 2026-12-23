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

function rig({ me = "b", room = pause(false), refuses = false, spectator = false, stands = false } = {}) {
    const Pause = load("mp/pause.js");
    const state = {
        link: { state: "live" },
        live: { me, members: [{ id: "a", host: true, name: "Hana" }, { id: "b", name: "Ari", spectator }], race: { session: "race", pause: room, stands } },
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
        race: { session: { redFlag: false } },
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
        Pause, state, std, game, sent, stop, command,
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

const SCREENS = [7, 8, 9, 16, 17, 18, 19];

test("a pause the game makes by itself, for a message or a loading screen, is never one of the room", async () => {
    for (const me of ["a", "b"]) {
        const r = rig({ me });
        await settle();
        r.sent.length = 0;
        // GameTypes.js PauseLayer: every one but UserPause (2) and, in the host's game, its own screens.
        for (let layer = 0; layer < 20; layer++)
            if (layer !== 2 && (me === "b" || !SCREENS.includes(layer)))
                for (const on of [true, false]) r.command(on, layer);
        r.command(true, null);
        assert.deepEqual([r.sent, r.game], [[], []]);
    }
});

async function host(opts) {
    const r = rig({ me: "a", ...opts });
    await settle();
    r.sent.length = 0;
    let at = 10;
    r.room = (on, by = "a") => r.change((s) => { s.live.race.pause = pause(on, by, at++); });
    return r;
}

test("the host's own screen pauses the room while it is open", async () => {
    for (const layer of SCREENS) {
        const r = await host();
        r.command(true, layer);
        assert.deepEqual(r.sent, [{ on: true }]);
        r.room(true);
        r.command(false, layer);
        assert.deepEqual(r.sent, [{ on: true }, { on: false }]);
        r.room(false);
        assert.deepEqual([r.game, r.open()[2]], [[], 0], "the game's own button is not pressed");
        r.stop();
        assert.equal(r.sent.length, 2);
    }
});

test("a screen that closes before the room's answer leaves no pause behind", async () => {
    const r = await host();
    r.command(true, 8);
    r.command(false, 8);
    assert.deepEqual(r.sent, [{ on: true }, { on: false }]);
    r.room(true);
    r.room(false);
    assert.deepEqual([r.sent.length, r.game, r.open()[2]], [2, [], 0]);
});

test("two screens at once are one pause, and one opened while the last closes pauses again", async () => {
    const r = await host();
    r.command(true, 9);
    r.room(true);
    r.command(true, 8);
    r.command(false, 9);
    assert.deepEqual(r.sent, [{ on: true }]);
    r.command(false, 8);
    r.command(true, 8);
    r.room(false);
    assert.deepEqual(r.sent, [{ on: true }, { on: false }, { on: true }]);
    r.room(true);
    r.command(false, 8);
    r.room(false);
    assert.deepEqual([r.sent.at(-1), r.sent.length, r.game], [{ on: false }, 4, []]);
});

test("a pause that is someone's already stays theirs when the host's screen closes", async () => {
    for (const by of ["a", "b"]) {
        const r = await host({ room: pause(true, by, 2) });
        r.command(true, 8);
        r.command(false, 8);
        assert.deepEqual([r.sent, r.game], [[], [true]]);
    }
    const r = await host();
    r.command(true, 8);
    r.room(true, "b");
    r.command(false, 8);
    assert.deepEqual([r.sent, r.game], [[{ on: true }], [true]], "a guest was sooner");
});

test("a guest who goes on while the host's screen is open is paused again", async () => {
    const r = await host();
    r.command(true, 8);
    r.room(true);
    r.room(false, "b");
    assert.deepEqual(r.sent, [{ on: true }, { on: true }]);
    r.room(true);
    r.command(false, 8);
    r.room(false);
    assert.deepEqual([r.sent.at(-1), r.game], [{ on: false }, []]);
});

test("the pit options the red flag opens are not a pause of the host's", async () => {
    const r = await host();
    r.std.race.session.redFlag = true;
    r.command(true, 8);
    r.command(false, 8);
    assert.deepEqual([r.sent, r.game], [[], []]);
});

test("a host's screen holds nobody after the session, the page or a lost connection", async () => {
    const over = await host();
    over.command(true, 8);
    over.room(true);
    over.change((s) => { s.live.race.session = null; s.live.race.pause = pause(false); });
    over.change((s) => { s.live.race.session = "race"; });
    assert.deepEqual([over.sent, over.game, over.open()[2]], [[{ on: true }], [], 0]);

    const page = await host();
    page.command(true, 8);
    page.room(true);
    page.stop();
    assert.deepEqual([page.sent.at(-1), page.open()], [{ on: false }, [0, 0, 0]]);

    const link = await host();
    link.command(true, 8);
    link.room(true);
    link.change((s) => { s.link.state = "down"; });
    link.command(false, 8);
    link.change((s) => { s.link.state = "live"; });
    assert.deepEqual(link.sent.filter((x) => "on" in x), [{ on: true }, { on: false }]);
});

test("a resume the host's room does not take shows on the game's own button", async () => {
    const r = await host();
    r.command(true, 8);
    r.room(true);
    r.command(false, 8);
    r.late();
    assert.deepEqual(r.game, [true]);
    r.command(false, 2);
    assert.deepEqual(r.sent.at(-1), { on: false });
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

test("a guest whose core stands with the host's never presses its own game", async () => {
    const r = rig({ stands: true });
    await settle();
    for (const on of [true, false, true])
        r.change((s) => { s.live.race.pause = pause(on, "a", s.live.race.pause.at + 1); });
    r.command(true, 2);
    assert.deepEqual(r.sent, [{ on: true }], "its button is still an order");
    r.stop();
    assert.deepEqual([r.game, r.sent.length], [[], 1]);
});

test("a guest's set-up and strategy screens pause the room with their reason", async () => {
    for (const [layer, why] of [[8, "setup"], [7, "strategy"], [19, "strategy"]]) {
        const r = rig({ stands: true });
        await settle();
        r.command(true, layer);
        assert.deepEqual(r.sent, [{ on: true, why }]);
        r.change((s) => { s.live.race.pause = pause(true, "b", 2); });
        r.command(false, layer);
        assert.deepEqual(r.sent[1], { on: false });
        r.change((s) => { s.live.race.pause = pause(false, "b", 3); });
        r.stop();
        assert.deepEqual([r.game, r.sent.length, r.open()], [[], 2, [0, 0, 0]]);
    }
});

test("a guest's other screens, a red flag's and a spectator's pause nobody", async () => {
    const r = rig({ stands: true });
    await settle();
    for (const layer of [3, 9, 15, 16, 17, 18])
        for (const on of [true, false]) r.command(on, layer);
    r.std.race.session.redFlag = true;
    r.command(true, 8);
    r.command(false, 8);
    assert.deepEqual(r.sent, []);
    const s = rig({ stands: true, spectator: true });
    await settle();
    s.command(true, 8);
    assert.deepEqual(s.sent, []);
});

test("a guest's screen stays open when someone goes on, and ends no pause of another", async () => {
    const r = rig({ stands: true });
    await settle();
    r.command(true, 8);
    r.change((s) => { s.live.race.pause = pause(true, "b", 2); });
    r.change((s) => { s.live.race.pause = pause(false, "a", 3); });
    r.late();
    assert.equal(r.sent.length, 1, "it does not pause again");
    r.change((s) => { s.live.race.pause = pause(true, "a", 4); });
    r.command(false, 8);
    assert.equal(r.sent.length, 1);
    r.command(true, 8);
    r.command(false, 8);
    assert.equal(r.sent.length, 1, "nor one that was there first");
});

test("a host whose core says that it stands asks for nothing with its screens", async () => {
    const r = await host({ stands: true });
    for (const layer of SCREENS)
        for (const on of [true, false]) r.command(on, layer);
    assert.deepEqual(r.sent, []);
    r.room(true, "b");
    r.room(false, "b");
    assert.deepEqual(r.game, [true, false], "a guest's pause is still pressed in the host's game");
});

test("the end of the host's page ends no pause of another", async () => {
    const r = await host();
    r.command(true, 8);
    r.room(true, "a");
    r.state.live.race.pause = pause(true, "b", 90);
    r.stop();
    assert.deepEqual(r.sent, [{ on: true }]);
});

test("the line says what the session stands for", () => {
    const { lineText } = load("main.js");
    const says = (me, why, who = "a", more = {}) => lineText({
        me, members: [{ id: "a", name: "Hana", host: true }, { id: "b", name: "Ari" }],
        race: { session: "race", paused: { by: "a" }, stands: true, stand: { clock: 3.5, why, by: who, who: { a: "Hana", b: "Ari" }[who] }, ...more },
    }, [], 1e12);
    assert.equal(says("b", "setup"), "Hana is changing the set-up");
    assert.equal(says("a", "setup", "b", { pause: pause(true, "b") }), "Ari is changing the set-up");
    assert.equal(says("b", "setup", "b", { pause: pause(true, "b") }), "The session stands while you change the set-up");
    assert.equal(says("b", "strategy"), "Hana is changing the strategy");
    assert.equal(says("b", "question"), "Hana is answering the team");
    assert.equal(says("b", "radio"), "Hana is reading a radio message");
    assert.equal(says("a", "radio"), null);
    assert.equal(says("b", "menu"), "Hana has a menu open");
    assert.equal(says("b", "overlay"), "Hana has the Steam overlay open");
    assert.equal(says("b", "replay"), "Hana is watching a replay");
    assert.equal(says("b", "replay", "a", { replay: null }), "Hana is watching a replay");
    const shared = { replay: { n: 1, by: "b", who: "Ari", clip: {} } };
    assert.equal(says("a", "replay", "b", shared), "Ari is showing a replay");
    assert.equal(says("b", "replay", "b", shared), null, "the player who shows it");
    assert.equal(says("a", "setup", "b", shared), "Ari is changing the set-up");
    assert.equal(says("b", "red_flag"), "The session is stopped by a red flag");
    assert.equal(says("b", "pause", "b", { pause: pause(true, "b") }), "You paused the session");
    assert.equal(says("b", "pause"), "Hana paused the session");
    assert.equal(says("b", ""), "Hana's game is standing still");
    assert.equal(says("a", ""), null);
    assert.equal(says("b", "a reason of a newer host"), "Hana's game is standing still");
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
});

test("a spectator's button stops only their own picture", async () => {
    const r = rig({ spectator: true });
    await settle();
    r.command(true, 2);
    assert.deepEqual(r.sent, []);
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
    assert.equal(lineText(both, [refused], now, null, null, true), null, "nothing of a running session lies over the pages before one");
    assert.equal(lineText(both, [{ ...refused, at: at - 60 }], now), "You paused the session");
    assert.equal(lineText(live({}), [{ ...refused, kind: "chat" }], now), null);
    assert.equal(lineText(live({}), [{ ...refused, kind: "race", text: "Ari resumed the session" }], now), "Ari resumed the session");
    for (const text of ["Hana paused the session", "The host's game is paused."])
        assert.equal(lineText(live({}), [{ ...refused, kind: "race", text }], now), null, "not after it went on");
    assert.match(lineText(live({ frames_stale: true }), [{ ...refused, kind: "stuck" }], now), /connection may have dropped/);
    const answers = live({ frames_stale: true });
    answers.members[0].ping_ms = 30;
    assert.equal(lineText(answers, [], now), "Hana's game is standing still");
    answers.members[0].connected = false;
    assert.match(lineText(answers, [], now), /connection may have dropped/);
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
