import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";
import { Words } from "./words-module.mjs";

const root = path.join(path.dirname(fileURLToPath(import.meta.url)), "../ui/swofty/addons/swofty.f1m-multiplayer");
let itself = false;
const load = (file, native, ...more) => {
    let made = null;
    vm.runInNewContext(fs.readFileSync(path.join(root, file), "utf8"), { define: (_d, f) => { made = f({ cameByItself: () => itself }, native, null, null, ...more); }, Promise, setTimeout, clearTimeout });
    return made;
};
const settle = () => new Promise(setImmediate);
const plain = (x) => JSON.parse(JSON.stringify(x));

const pause = (on, by = "", at = 1) => ({ on, by, who: by && { a: "Hana", b: "Ari" }[by], at });

function rig({ me = "b", room = pause(false), refuses = false, spectator = false, stands = false, holds, at = "Race" } = {}) {
    itself = false;
    const screens = [];
    const panel = { base: {}, shown: [], setState(s) { this.shown.push(s.paused); } };
    const engine = { heard() {} };
    const stage = { race: true, isRaceStage() { return this.race; } };
    const pits = { _pitHelper: { carID: 5, hasChanges: false } };
    const Pause = load("mp/pause.js", {
        create: () => ({
            wrap: (_id, name, spec) => assert.equal(spec.when({}, name === "ControlPanel" ? panel : pits), false),
            watchScreen: (f) => { screens.push(f); f({ name: at }); }, remove: () => screens.splice(0),
        }),
    });
    const state = {
        link: { state: "live" },
        live: { me, members: [{ id: "a", host: true, name: "Hana" }, { id: "b", name: "Ari", spectator }], race: { session: "race", pause: room, stands, holds } },
    };
    const watches = [];
    const heard = [];
    const timers = [];
    const game = [];
    const sent = [];
    const went = [];
    const goTo = (name) => screens.slice().forEach((f) => f({ name }));
    const command = (value, layer) => heard.slice().forEach((f) => f({ car: null, command: "pause", args: { value, layer } }));
    const events = { SimPauseChange: (on, layer) => { game.push(layer === 2 ? on : [on, layer]); command(on, layer); } };
    const stock = events.SimPauseChange;
    const std = {
        screen: { view: "RaceWeekend" },
        log: { warn() {} },
        native: { on: (_n, f) => { heard.push(f); return () => heard.splice(heard.indexOf(f), 1); } },
        race: { session: { redFlag: false } },
        after: (_ms, f) => { const t = { f, remove() { timers.splice(timers.indexOf(t) >>> 0, 1); } }; timers.push(t); return t; },
        game: {
            require: async (id) => ({
                "project/modules/raceWeekend/RaceWeekendEvents": events,
                "project/utils/RaceWeekendNavigation": { set: (id) => { went.push(id); goTo("Race"); } },
                "project/data/RaceWeekendScreens": { ScreenID: { Race: 2 } },
                "project/modules/raceWeekend/utils/StageManager": { StageManager: stage },
                "common/core/Engine": { sendEvent: (...a) => { went.push(...a); engine.heard(...a); } },
            })[id],
        },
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
        Pause, state, std, game, sent, stop, command, events, stock, went, goTo, panel, stage, engine, helper: pits._pitHelper,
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

const T = 1_000_000;
const hold = (by, why = "setup", at = T) => ({ by, who: { a: "Hana", b: "Ari", c: "Bea" }[by], why, at });
// The room with these screens open, as the host's launcher tells it.
const holding = (s, open, let_go = {}) => {
    s.live.race.holds = { open, go_on_after_ms: 45000, let_go };
    s.live.race.pause = open.length ? { ...pause(true, open[0].by, open[0].at), why: open[0].why } : pause(false, "", (s.live.race.pause.at || 1) + 1);
};
const free = { open: [], go_on_after_ms: 45000, let_go: {} };

test("play while another's set-up is open is answered before the game goes on, on the host's page and a guest's", async () => {
    for (const [me, by, name] of [["a", "b", "Ari"], ["b", "a", "Hana"]]) {
        const r = rig({ me, stands: true, holds: free });
        await settle();
        r.change((s) => holding(s, [hold(by)]));
        r.game.length = r.sent.length = 0;
        r.events.SimPauseChange(false, 2);
        assert.deepEqual(r.game, [], "the game never runs on, at no speed");
        assert.deepEqual(r.sent, [{ on: false }], "the button's own pause ends");
        assert.deepEqual(r.panel.shown, [true]);
        assert.equal(r.Pause.note(Date.now()), "Waiting for " + name + ": in the set-up");
        assert.equal(r.Pause.note(Date.now() + 60000), null);
        r.change((s) => holding(s, []));
        assert.deepEqual(r.game, me === "a" ? [false] : [], "the host's game goes on with the room");
        r.events.SimPauseChange(true, 2);
        assert.equal(r.game.at(-1), true, "the button is the game's again");
        r.stop();
        assert.equal(r.events.SimPauseChange, r.stock);
    }
});

test("a press the page couldn't take is put right at once", async () => {
    const r = rig({ me: "a", stands: true, holds: free });
    await settle();
    r.change((s) => holding(s, [hold("b", "strategy"), hold("c")]));
    r.game.length = 0;
    r.command(false, 2);
    assert.deepEqual(r.game, [true]);
    assert.equal(r.Pause.note(Date.now()), "Waiting for Ari: in the strategy, and 1 more");
});

test("each player's screens are told as they open and close, the host's too", async () => {
    for (const me of ["a", "b"]) {
        const r = rig({ me, stands: true, holds: free });
        await settle();
        r.sent.length = 0;
        r.goTo("PitOptions");
        r.command(true, 8);
        assert.deepEqual(r.sent, [{ on: true, why: "setup", screen: true }]);
        r.change((s) => holding(s, [hold(me)]));
        assert.deepEqual(r.game, [], "the screen itself holds the game");
        r.command(false, 8);
        r.goTo("Race");
        assert.deepEqual(r.sent.slice(1), [{ on: false, why: "setup", screen: true }]);
        r.goTo("StrategyViewSelection");
        r.goTo("StrategyViewEditor");
        r.goTo("StrategyViewSelection");
        r.goTo("Race");
        assert.deepEqual(r.sent.slice(2), [{ on: true, why: "strategy", screen: true }, { on: false, why: "strategy", screen: true }]);
        r.goTo("DataView");
        assert.equal(r.sent.length, 4);
    }
});

test("the host's game stays paused when its own screen closes before another's", async () => {
    const r = rig({ me: "a", stands: true, holds: free });
    await settle();
    r.goTo("PitOptions");
    r.change((s) => holding(s, [hold("a")]));
    r.change((s) => holding(s, [hold("a"), hold("b")]));
    assert.deepEqual(r.game, [true]);
    r.goTo("Race");
    r.change((s) => holding(s, [hold("b")]));
    assert.deepEqual(r.game, [true]);
    r.change((s) => holding(s, []));
    assert.deepEqual(r.game, [true, false]);
});

const lights = (r, on) => r.change((s) => { s.live.race.lights = on ? { waiting_for: ["b"], wait_until_ms: 1 } : null; });

test("a pause that ends while the race waits before its lights leaves the host's game paused", async () => {
    const r = await host();
    lights(r, true);
    r.room(true, "b");
    assert.deepEqual(r.game, [true]);
    r.room(false, "b");
    assert.deepEqual(r.game, [true], "the race still waits");
    lights(r, false);
    assert.deepEqual(r.game, [true, false]);
    r.room(true, "b");
    r.room(false, "b");
    assert.deepEqual(r.game, [true, false, true, false], "later pauses count as ever");
});

test("the end of the wait at the lights ends no pause of the room", async () => {
    const r = await host();
    lights(r, true);
    r.room(true, "b");
    lights(r, false);
    assert.deepEqual(r.game, [true]);
    r.room(false, "b");
    assert.deepEqual(r.game, [true, false]);
});

test("a page that starts anew at the lights ends the pause of the one before it, once it is told to", async () => {
    const still = (r, on) => r.change((s) => { s.live.race.still_paused = on; });
    const r = await host();
    lights(r, true);
    r.room(true, "b");
    r.room(false, "b");
    r.stop();
    assert.deepEqual(r.game, [true], "the race still waits");
    const next = await host();
    lights(next, true);
    lights(next, false);
    assert.deepEqual(next.game, [], "it knows of no pause");
    still(next, true);
    assert.deepEqual([next.game, next.sent], [[false], []], "that is no press of the player's");
    assert.equal(next.Pause.endPause(), true, "the panel's button does it again");
    still(next, false);
    assert.equal(next.Pause.endPause(), false);
    assert.deepEqual(next.game, [false, false]);
    next.room(true, "b");
    still(next, true);
    assert.deepEqual([next.Pause.endPause(), next.game], [false, [false, false, true]], "a paused room starts no race");
});

test("a room that knows who the host went on without leaves the way to end a forgotten pause as it is", async () => {
    const let_go = { a: 5, b: 5 };
    const still = (r) => r.change((s) => { s.live.race.still_paused = true; });
    const guest = rig({ stands: true, holds: { ...free, let_go } });
    await settle();
    guest.goTo("PitOptions");
    guest.goTo("Race");
    assert.equal(guest.Pause.endPause(), false);
    const r = await host({ stands: true, holds: { ...free, let_go } });
    r.goTo("PitOptions");
    r.goTo("Race");
    r.change((s) => holding(s, []));
    still(r);
    assert.deepEqual(r.game, [false]);
    assert.equal(r.Pause.endPause(), true);
    assert.deepEqual(r.game, [false, false]);
});

test("the host's own press of play still lets the race at its lights go", async () => {
    const r = await host();
    lights(r, true);
    r.command(false, 2);
    assert.deepEqual([r.sent, r.game], [[{ on: false }], []], "the game took the press already");
});

test("a red flag's screen, a spectator's and an older room's hold nothing", async () => {
    const r = rig({ stands: true, holds: free });
    await settle();
    itself = true;
    r.goTo("PitOptions");
    r.goTo("Race");
    itself = false;
    r.std.race.session.redFlag = true;
    r.goTo("PitOptions");
    r.goTo("Race");
    assert.deepEqual(r.sent, []);
    const s = rig({ stands: true, holds: free, spectator: true });
    await settle();
    s.goTo("PitOptions");
    assert.deepEqual(s.sent, []);
    const old = rig({ stands: true });
    await settle();
    old.goTo("PitOptions");
    old.command(true, 8);
    assert.deepEqual(old.sent, [{ on: true, why: "setup" }]);
    old.change((s) => { s.live.race.pause = pause(false, "a", 3); });
    old.events.SimPauseChange(false, 2);
    assert.deepEqual(old.game, [false], "nobody's screen stops a press there");
});

test("the host's going on closes the screen by the game's own way and says so", async () => {
    for (const [name, went, game] of [["PitOptions", ["ClosePitOptions", 2], []], ["StrategyViewEditor", [2], [[false, 19]]]]) {
        const r = rig({ stands: true, holds: free });
        await settle();
        r.goTo(name);
        r.change((s) => holding(s, [hold("b")]));
        r.sent.length = 0;
        r.change((s) => holding(s, [], { b: 7 }));
        assert.deepEqual([r.went, r.game, r.sent], [went, game, []]);
        assert.equal(r.Pause.note(Date.now()), "Hana went on without waiting. Only what you had confirmed counts.");
        r.goTo(name);
        r.change((s) => { s.live.race.rate = 2; s.live.race.holds = { ...s.live.race.holds }; });
        assert.equal(r.went.length, went.length, "it can be opened again");
        assert.equal(r.sent.length, 1);
        r.change((s) => holding(s, [hold("b")]));
        r.change((s) => holding(s, [], { b: 9 }));
        assert.equal(r.went.length, 2 * went.length);
    }
});

test("what isn't confirmed is thrown away as the game does it, in every session", async () => {
    const cancel = ["ClosePitOptions", "CancelActiveSessionSetup", 5, 2], plainly = ["ClosePitOptions", 2];
    for (const [race, hasChanges, went] of [[true, true, cancel], [true, false, plainly], [false, true, cancel], [false, false, cancel]]) {
        const r = rig({ stands: true, holds: free });
        await settle();
        r.stage.race = race;
        r.helper.hasChanges = hasChanges;
        r.goTo("PitOptions");
        r.change((s) => holding(s, [hold("b")]));
        r.change((s) => holding(s, [], { b: 7 }));
        assert.deepEqual(r.went, went);
    }
    const r = rig({ stands: true, holds: free });
    await settle();
    r.helper.carID = -1;
    r.goTo("PitOptions");
    r.change((s) => holding(s, [hold("b")]));
    r.change((s) => holding(s, [], { b: 7 }));
    assert.deepEqual(r.went, [], "a car it doesn't know keeps its screen");
});

test("a badly damaged wing the game marked as the screen opened isn't left marked when the host goes on", async () => {
    for (const race of [true, false]) {
        const r = rig({ stands: true, holds: free });
        await settle();
        r.stage.race = race;
        // PitOptionsView.componentWillMount marks it in the game, and its helper counts that as a change.
        const marked = new Set([r.helper.carID]);
        r.helper.hasChanges = true;
        r.engine.heard = (name, car) => { if (name === "CancelActiveSessionSetup") marked.delete(car); };
        r.goTo("PitOptions");
        r.command(true, 8);
        r.change((s) => holding(s, [hold("b")]));
        assert.equal(marked.size, 1);
        r.change((s) => holding(s, [], { b: 7 }));
        assert.equal(marked.size, 0);
        assert.equal(r.went.at(-1), 2, "and only then the screen goes");
        assert.ok(!r.went.some((x) => /^(PitStopRequested|SubmitActiveSessionSetup)$/.test(x)), "no stop and no wing is ordered");
    }
});

test("an order that was lost on the way to the host is told again", async () => {
    const r = rig({ stands: true, holds: free });
    await settle();
    r.goTo("PitOptions");
    r.change((s) => holding(s, [hold("b")]));
    r.goTo("Race");
    await settle();
    r.late();
    assert.deepEqual(r.sent.map((s) => s.on), [true, false, false]);
    await settle();
    r.change((s) => holding(s, []));
    r.late();
    assert.equal(r.sent.length, 3);
});

test("a page that starts anew puts right what the room has of its screens", async () => {
    const closed = rig({ stands: true, holds: { ...free, open: [hold("b")] }, room: pause(true, "b") });
    await settle();
    closed.change((s) => holding(s, [hold("b"), hold("a")]));
    assert.deepEqual(closed.sent, [{ on: false, why: "setup", screen: true }]);
    const open = rig({ me: "a", stands: true, holds: free, at: "PitOptions" });
    await settle();
    assert.deepEqual(open.sent, [{ holds: true, lights: true }, { on: true, why: "setup", screen: true }]);
    open.stop();
    assert.deepEqual(open.sent.at(-1), { on: false, why: "setup", screen: true });
});

test("what the room didn't take is told again", async () => {
    const r = rig({ stands: true, holds: free, refuses: true });
    await settle();
    r.goTo("PitOptions");
    await settle();
    assert.equal(r.sent.length, 1);
    r.late();
    assert.deepEqual(r.sent[1], r.sent[0]);
});

test("only the host can go on, and only after the time the room names", async () => {
    const r = rig({ me: "a", stands: true, holds: free });
    await settle();
    r.change((s) => holding(s, [hold("a", "setup", T - 90000), hold("b")]));
    assert.deepEqual([44000, 46000].map((ms) => r.Pause.late(T + ms)), [false, true]);
    r.Pause.goOn();
    assert.deepEqual(r.sent.at(-1), { go_on: true });
    r.change((s) => holding(s, [hold("a", "setup", T - 90000)]));
    assert.equal(r.Pause.late(T + 46000), false, "its own screen is the host's to close");
    const g = rig({ stands: true, holds: free });
    await settle();
    g.change((s) => holding(s, [hold("a")]));
    assert.equal(g.Pause.late(T + 90000), false);
});

const WAY_OUT = "Leave the room in the launcher to go on alone.";

test("the line says what the session stands for", () => {
    const { lineText } = load("main.js");
    const says = (me, why, who = "a", more = {}) => lineText({
        me, members: [{ id: "a", name: "Hana", host: true }, { id: "b", name: "Ari" }],
        race: { session: "race", paused: { by: "a" }, stands: true, stand: { clock: 3.5, why, by: who, who: { a: "Hana", b: "Ari" }[who] }, ...more },
    }, [], 1e12)?.replace(me === "b" && who !== "b" ? ". " + WAY_OUT : "", "") ?? null;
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
    assert.deepEqual(r.sent, [{ holds: true, lights: true }]);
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
    assert.equal(lineText(old, [], now), "Hana's game is paused. " + WAY_OUT);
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
    assert.equal(lineText(answers, [], now), "Hana's game is standing still. " + WAY_OUT);
    answers.members[0].connected = false;
    assert.match(lineText(answers, [], now), /connection may have dropped/);
    assert.equal(lineText(live({}), [], now, "The session is still running."), "The session is still running.");
    assert.equal(lineText({ ...both, race: { ...both.race, session: null } }, [refused], now), null, "only during a session");
});

test("a guest reads the way out for as long as its race stands", () => {
    const { lineText } = load("main.js");
    const now = 1e12;
    const live = (race, me = "b") => ({ me, members: [{ id: "a", name: "Hana", host: true, ping_ms: 30 }, { id: "b", name: "Ari" }, { id: "c", name: "Bo" }],
        race: { session: "race", ...race } });
    const stands = [
        { paused: { by: "a" }, pause: pause(true, "a") },
        { paused: { by: "a" }, stand: { clock: 7, why: "pause", by: "a", who: "Hana" } },
        { paused: { by: "c" }, pause: pause(true, "c") },
        { frames_stale: true },
        { frames_stale: true, paused: { by: "b" }, pause: pause(true, "b") },
    ];
    for (const race of stands) {
        const said = lineText(live(race), [], now);
        assert.ok(said.endsWith(". " + WAY_OUT) && !said.includes(".."), said);
        assert.equal(lineText(live(race), [], now + 3_600_000), said, "an hour later, after a restart of the launcher too");
        const other = { id: 1, kind: "race", text: "Bo is back", at: now / 1000 };
        assert.equal(lineText(live(race), [other], now), said, "beside another notice");
        const refused = { ...other, kind: "order_refused", text: "No." };
        assert.equal(lineText(live(race), [refused], now), "No.");
        assert.equal(lineText(live(race), [refused], now + 9000), said, "again after it");
        assert.ok(!(lineText(live(race, "a"), [], now) || "").includes(WAY_OUT), "the host goes on itself");
    }
    assert.equal(lineText(live({}), [], now), null, "nothing stands");
    for (const session of ["race", null]) {
        assert.equal(lineText(live({ session, at_lights: true }), [], now), "Waiting for the host's race to start. " + WAY_OUT);
        assert.equal(lineText(live({ session, at_lights: false }), [], now), null);
    }
    assert.equal(lineText(live({ at_lights: true, ...stands[1] }), [], now), "Hana paused the session. " + WAY_OUT, "a real pause goes first");
});

test("a guest whose race stands before its lights reads who it waits for", () => {
    const { lineText } = load("main.js");
    const live = (race, more) => ({ me: "b", members: [{ id: "a", name: "Hana", host: true }, { id: "b", name: "Ari" }], race: { session: null, ...race }, ...more });
    const waits = { scene: { stage: 9, step: "waiting" } };
    assert.equal(lineText(live(waits), [], 0), "Waiting for Hana");
    assert.equal(lineText({ ...live(waits), members: [{ id: "b", name: "Ari" }] }, [], 0), "Waiting for the host");
    assert.equal(lineText(live({ scene: { stage: 9, step: "starting" } }), [], 0), null, "the scene has the screen to itself");
    assert.equal(lineText(live({ scene: null }), [], 0), null);
    assert.equal(lineText(live({ ...waits, session: "race" }), [], 0), null, "the host's race is there");
    assert.equal(lineText(live(waits), [], 0, null, null, true), null);
    assert.equal(lineText(live({ ...waits, at_lights: true }), [], 0), "Waiting for the host's race to start. " + WAY_OUT, "at its lights it reads the way out too");
    assert.equal(lineText(live({ ...waits, at_lights: true, stand: { clock: 7, why: "pause", by: "a", who: "Hana" }, paused: { by: "a" } }), [], 0), "Hana paused the session. " + WAY_OUT);
});

test("while the race waits before its lights, everyone reads whose game still loads", () => {
    const members = [{ id: "a", name: "Hana", host: true }, { id: "b", name: "Ari" }, { id: "c", name: "Bo" }, { id: "d", name: "Cleo" }, { id: "e", name: "Dee" }, { id: "f", name: "Eli" }];
    const says = (me, loading, more) => load("main.js", undefined, Words).lineText({ me, members, race: { session: "race", paused: { by: "a" }, loading,
        stand: { clock: 0, why: "loading", by: "c", who: "Bo" }, ...more } }, [], 0);
    assert.equal(says("b", ["c"], { at_lights: true }), "Waiting for Bo to load. " + WAY_OUT);
    assert.equal(says("b", ["c", "d"], { at_lights: true }), "Waiting for Bo and Cleo to load. " + WAY_OUT);
    assert.equal(says("b", ["c", "d", "e", "f"], { at_lights: true }), "Waiting for Bo, Cleo and 2 more to load. " + WAY_OUT);
    assert.equal(says("c", ["c"], { at_lights: true }), "Waiting for the host's race to start. " + WAY_OUT, "not for itself");
    assert.equal(says("a", ["c"]), "Waiting for Bo to load", "a host without the panel");
    assert.equal(says("a", undefined, { lights: { waiting_for: ["c"] } }), "Waiting for Bo to load");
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
