import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { placeIn } from "./place-module.mjs";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const source = fs.readFileSync(path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer/mp/link.js"), "utf8");
const log = [];
const clock = { t: 0 };
const kit = {
    h: (type, props, ...kids) => ({ type, props: props || {}, kids }),
    cls: (...a) => a.filter((x) => typeof x === "string").join(" "),
    Icon: "Icon", Rule: "Rule", ICONS: { lost: "cross", warning: "warningTriangle", waiting: "timer" },
    use: () => { log.push("use"); return () => log.push("release"); },
};
const motion = {
    enter: (el, kind) => { log.push("enter " + kind); },
    leave: () => { log.push("leave"); },
    stop: () => { log.push("stop"); },
};

// What the page has on screen, by class, and who else claims the place at the top.
const onScreen = new Set();
const place = placeIn({ document: { querySelector: (what) => ([...onScreen].some((c) => what.split(", ").includes(c)) ? {} : null) } });

const link = (() => {
    let made = null;
    class FakeDate extends Date { static now() { return clock.t; } }
    vm.runInNewContext(source, { define: (_d, f) => { made = f(kit, motion, place); }, Promise, Date: FakeDate });
    return made;
})();
const m = link.model;
const shipped = m.OPTIONS.dialog;
const plain = (x) => JSON.parse(JSON.stringify(x));

const member = (id, name, more) => Object.assign({ id, name, team: 1, connected: true, ready: false }, more || {});
function room(live, more) {
    return Object.assign({
        error: null, room: { code: "F1-TEST", host: false }, link: { state: "live" }, notices: [],
        live: Object.assign({
            me: "b", members: [member("a", "Ari", { host: true }), member("b", "Bea")],
            day: { date: "2024-03-01" }, race: null, host_left: false, not_live: null, blocked: null, paused: null,
        }, live || {}),
    }, more || {});
}
const asHost = (live, more) => room(Object.assign({ me: "a" }, live), more);

function watch() {
    const mem = m.remember();
    return {
        mem,
        at: (t, state, feed, native, ready = true) => plain(m.follow(mem, m.facts(state), m.gameSide(native || "open", feed), t, ready)),
        ok: (t, key) => m.acknowledge(mem, key, t),
    };
}

const REASONS = {
    removed: ["the host removed you from the room", "the host removed you from this lobby"],
    banned: ["your account is banned from the launcher"],
    replaced: ["this account connected to the room from somewhere else"],
    away_too_long: ["the room dropped you while your launcher was away"],
    room_closed: ["the room closed", "no such room"],
    no_access: ["your Discord account does not have F1 Manager 2024 multiplayer access", "your Discord account no longer has multiplayer access", "the server doesn't offer F1 Manager 2024 multiplayer yet"],
    launcher_gone: ["The launcher isn't answering.", "The launcher isn't answering. Keep it open while you play in a room.", "The launcher answered 500.",
        "Start the game from the launcher while you are in a room: the launcher runs the room.", "the launcher's career bridge is not available"],
    not_connected: ["the room is not connected", "the room's live connection dropped", "the connection to Swofty Std native closed", "couldn't reach the server"],
    launcher_old: ["This launcher has no Swofty Std native files for F1 Manager 2024: update the launcher, then try again.",
        "this Swofty Std can't make season careers; update the launcher", "this Swofty Std can't save a new career once it opens; update the launcher",
        "career.live (the std-native core isn't installed)"],
    version: ["Your F1 Manager 2024 (unknown build) can't play a Multiplayer Career with this launcher yet: race.puppet unavailable.",
        "exe is not a known file", "unavailable: not in this build of Swofty Std native"],
    live_off: ["live is off until the game starts again: the race order of the running session is not laid out as expected", "race.puppet.writes"],
    other_mod: ["conflicting mod UE4SS"],
    addons: ["get the room's addons first (Get room addons on the Multiplayer page): a.b 1.0.0", "the registry has no a.b 1.0.0"],
    host_starting: ["the host's game hasn't started the room's live session yet", "the host's game has not started the live session", "no live report yet"],
    own_weekend: ["your game is in a race weekend of its own"],
    slot: ["the launcher named no slot", "the game reported a slot name the launcher can't use", "the game reported no slot the launcher can use",
        "the new career did not save into a slot", "no save is named for the season career, so none is loaded",
        "Couldn't find the saved career after 5 tries. Your saves are untouched, try again."],
    no_career: ["the career did not open", "the launcher's new career has no team or manager", "no career is loaded",
        "no career is loaded (the save handler does not read)", "no AI teams manager (no career is loaded)", "the game has no world to load into",
        "a handback runs at a career screen", "a load runs from the main menu, the career or a race weekend"],
    season: ["the career that opened is not the 2021 season", "unknown career type x", "no saved stage to resume"],
    save_failed: ["the game did not start the save", "the save did not finish in 30 s", "SaveGameHandler_SaveSlot faulted",
        "the player's autosave does not read, so no copy of it was made", "the save was not written: x", "the received career's save file does not name its career",
        "the file did not write"],
    career_failed: ["the game's LoadImage refused the image", "the bytes are not an SQLite database image", "the game's export gave no image",
        "the image is larger than 10 bytes", "the game's RebuildCache faulted", "GameStartParams_InitLoad or GameFlow_StartGame faulted"],
    day_failed: ["the game's AdvanceDays faulted", "the run stopped at day 5, not day 6", "day 4 is not ahead (the last day that ended is 5)"],
    session_not_running: ["no race session is running", "no race session is loaded (the game has no race sim yet)", "this game's session is not running",
        "the race's command handlers are not captured yet", "the session had already started", "std.gate.start: refused (no session start is held)",
        "the weekend's set-ups are not there yet", "race.puppet finish needs race.puppet begin first"],
    ended: ["this session was finished already", "this session is ending already", "the host's session is over"],
    ahead: ["the host is in its next session"],
    retiring: ["the car is retiring"],
    in_pits: ["the car is already in the pits"],
    no_pit_call: ["the car has no pit call to cancel"],
    setup_fitting: ["the car's last set-up is still being fitted"],
    setup_garage: ["the car is not in its garage"],
    setup_race: ["the fuel and set-up of a car do not change during a race",
        "the car's parc ferme is locked: only the front wing can change (agree_break sends the car to the pit lane start)"],
    tyre_set: ["the car does not have that tyre set", "that tyre set is another compound in the host's game"],
    not_your_car: ["only the player's own team can answer this game's team radio", "another player's car stays with that player while its game is in the room",
        "the game changes these only for its own player's cars; car_setup gives another player's", "car 40 is not a car index", "car 21 is not in this session (20 cars)"],
    order_not_taken: ["the game did not take the order for this car", "the car's orders do not read", "the car's orders do not take a write",
        "the game did not take the set-up for this car", "the game did not take the run plan for this car", "the game did not take the part change for this car",
        "the car's pit state does not read", "the game's own set-up change faulted", "the game's SetPlaybackRate faulted"],
    busy: ["busy", "call 7 is still in flight", "a career is already being started"],
    trade_unknown: ["team 3 is not a human team (set_human_teams first)"],
    not_in_game: ["not armed (no addon on asks for it)", "unknown command x", "std.career missing at the hub", "Swofty Std native is not running",
        "std.career.newCareer or std.career.loadGame missing", "race.control is off", "x did not list race.control in its manifest's native permissions"],
    not_understood: ["pit_call_in needs {\"value\": n}", "a team id is a whole number", "the launcher asked for `x`", "not a call: it has no method",
        "radio needs {\"accept\": true | false, \"dilemma\": 1..7}", "the args are not JSON", "an import's mode is live or reload"],
    refused: ["The room refused it.", "the room refused it"],
};

test("every reason the page, the launcher and the game give has a text of its own", () => {
    for (const [code, raws] of Object.entries(REASONS))
        for (const raw of raws) {
            assert.equal(m.cause(raw), code, raw);
            assert.equal(m.say(raw), m.SAYS[code]);
        }
    for (const [code] of m.CAUSES)
        assert.ok(m.SAYS[code], code + " has no text");
});

test("an unknown reason gets the general text and never the raw one", () => {
    for (const raw of ["0xc0000005 at Foo::Bar", "", null, undefined])
        assert.equal(m.say(raw), m.SAYS.general);
    assert.equal(m.say(new Error("The launcher isn't answering.")), m.SAYS.launcher_gone);
});

test("every text is short, plain and complete", () => {
    const people = [{ own: true, host: "", name: "Bartholomew-Maximilian von Testen", can: "read the race", missing: 1, names: "One, Two" },
        { own: false, host: "Alexandria Featherstonehaugh", name: "Eleven char", can: "read the race", missing: 0, names: "One" }, { name: "Bea", can: "read the race", names: "One" }];
    for (const [key, text] of Object.entries(m.TEXTS))
        for (const p of people) {
            const t = typeof text === "function" ? text(p) : text;
            const [id] = key.split(":");
            assert.ok(m.RULES[id], key + " has no rule");
            assert.ok(t.line && t.line.length <= 32, key + ": " + t.line);
            assert.ok(t.head && t.head.length <= 14, key + ": " + t.head);
            const all = [t.head, t.line, t.way, t.title, t.body].filter(Boolean).join(" ");
            assert.doesNotMatch(all, /undefined|—|versus|(?<!Barthol[\w-]*)\.\.\.|!|\b(he|she|his|her)\b/i, key);
            assert.equal(!!t.title, !!t.body, key);
            assert.ok(t.way || !t.body || key === "paused:band", key + " has no way on without the dialog");
            for (const way of [t.way, t.later].filter(Boolean))
                assert.ok(way.length <= 32, key + ": " + way);
            if (t.body) {
                assert.ok(t.title.length <= 56, key + ": " + t.title);
                assert.ok(t.body.split(/[.?](?:\s|$)/).filter(Boolean).length <= 2, key + " says more than two sentences: " + t.body);
                assert.ok(t.body.length <= 190, key + " is " + t.body.length + " long");
            }
        }
    for (const [id, r] of Object.entries(m.RULES))
        if (r.screen !== undefined && id !== "join")
            assert.ok(m.textFor({ id, code: null, p: people[0] }).body, id + " can take the screen and has nothing to say");
});

test("a healthy room shows nothing and asks for no timer", () => {
    assert.deepEqual(watch().at(0, room()), { line: null, dialog: null, due: null });
    assert.deepEqual(watch().at(0, { room: null }), { line: null, dialog: null, due: null });
    assert.deepEqual(watch().at(0, null), { line: null, dialog: null, due: null });
});

const down = () => room({}, { link: { state: "down", why: "the room's live connection dropped" } });

test("a short drop is never shown", () => {
    const w = watch();
    const first = w.at(0, down());
    assert.equal(first.line, null);
    assert.equal(first.due, 2500);
    assert.equal(w.at(2000, room()).line, null);
    assert.deepEqual(w.at(4000, room()), { line: null, dialog: null, due: null });
});

test("a connection that comes and goes keeps one steady line, then says it is back once", () => {
    const w = watch();
    w.at(0, down());
    const seen = [];
    for (let t = 2500; t < 20000; t += 500)
        seen.push(w.at(t, t % 1500 < 500 ? room() : down()).line?.key);
    assert.deepEqual([...new Set(seen)], ["lost:"], "it never leaves or changes while the link flaps");
    w.at(20000, down());
    assert.equal(w.at(20100, room()).line.key, "lost:", "it stays for a moment after the link is back");
});

test("back in the room is said once the link is live, not while it is trying", () => {
    const w = watch();
    w.at(0, down());
    w.at(3000, down());
    assert.equal(w.at(9000, room({}, { link: { state: "connecting" } })).line.key, "lost:");
    assert.equal(w.at(15000, room({}, { link: { state: "connecting" } })).line.key, "lost:");
    w.at(16000, room());
    const back = w.at(17600, room());
    assert.equal(back.line.text, "You're in the room again");
    assert.equal(w.at(17600 + back.due, room()).line, null);
});

test("a long drop says what helps, never to close the game, and promises no room back", () => {
    const w = watch();
    w.at(0, down());
    assert.equal(w.at(29000, down()).long, null);
    assert.equal(w.at(30000, down()).long, "Check internet, it keeps trying");
    const before = w.at(179000, down());
    assert.equal(before.long, "Check internet, it keeps trying");
    assert.equal(before.due, 1000, "it looks again when the next words are due");
    const last = w.at(180000, down());
    assert.equal(last.long, "Restart launcher, not the game");
    const { body } = w.at(181000, down()).dialog;
    assert.match(body, /restart the launcher and leave the game open\.$/);
    assert.doesNotMatch([last.line.text, last.long, body].join(" "), /close|quit|press play|restart the game|keep playing|come back|comes back|back in/i);
    w.at(182000, room());
    w.at(184000, room());
    assert.equal(w.at(190000, room()).long ?? null, null);
});

test("a long drop takes the screen once, and the line stays after OK", () => {
    const w = watch();
    w.at(0, down());
    assert.equal(w.at(29000, down()).dialog, null);
    const d = w.at(30000, down()).dialog;
    assert.equal(d.title, "No connection to the room");
    w.ok(31000, d.key);
    const after = w.at(31000, down());
    assert.equal(after.dialog, null);
    assert.equal(after.line.key, "lost:");
    w.at(70000, room());
    w.at(72000, room());
    w.at(80000, down());
    assert.equal(w.at(141000, down()).dialog, null, "not again within five minutes");
});

const slowRoom = (more) => room({ members: [member("a", "Ari", { host: true, ping_ms: 900 }), member("b", "Bea", { ping_ms: 900 })] }, more);

test("a weak connection is never said: not a slow one, nor one that dropped often", () => {
    const quiet = { line: null, dialog: null, due: null };
    let w = watch();
    for (let t = 0; t <= 180000; t += 500)
        assert.deepEqual(w.at(t, slowRoom()), quiet);
    w = watch();
    let t = 0;
    for (let i = 0; i < 6; i++, t += 20000) {
        assert.equal(w.at(t, down()).line, null);
        assert.equal(w.at(t + 1000, slowRoom()).line, null);
        assert.deepEqual(w.at(t + 2600, slowRoom()), quiet, "and nothing says it is back");
    }
    for (; t <= 300000; t += 500)
        assert.deepEqual(w.at(t, slowRoom()), quiet);
});

test("a weak connection that is lost says so as fast as any other, and says once that it is back", () => {
    const weak = watch();
    const good = watch();
    for (let t = 0; t < 60000; t += 20000) {
        weak.at(t, down());
        weak.at(t + 1000, slowRoom());
        weak.at(t + 2600, slowRoom());
    }
    weak.at(60000, slowRoom());
    good.at(60000, room());
    const lost = (t) => {
        const got = weak.at(t, slowRoom({ link: { state: "down" } }));
        assert.deepEqual(got, good.at(t, room({}, { link: { state: "down" } })));
        return got;
    };
    assert.deepEqual([lost(61000).line, lost(63499).line, lost(63500).line.key], [null, null, "lost:"]);
    assert.ok(lost(91000).dialog, "the box comes after the same 30 seconds");
    weak.at(92000, slowRoom());
    const back = weak.at(93500, slowRoom());
    assert.equal(back.line.key, "back:room");
    assert.deepEqual(weak.at(93500 + back.due, slowRoom()), { line: null, dialog: null, due: null });
});

test("no sheet takes a limit of the game's off with none, which the game's page keeps", () => {
    const folder = path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer/mp");
    for (const file of fs.readdirSync(folder).filter((f) => f.endsWith(".css")))
        assert.doesNotMatch(fs.readFileSync(path.join(folder, file), "utf8"), /max-(width|height):\s*none/, file);
});

test("the host gone: line, then the screen, then what happens to the career", () => {
    const w = watch();
    const gone = (n) => room({ host_left: true }, { notices: n || [] });
    w.at(0, gone());
    assert.equal(w.at(4000, gone()).line.text, "You can keep working");
    const d = w.at(25000, gone()).dialog;
    assert.match(d.body, /career is safe.*by itself.*come back later/);
    const idle = watch();
    const racing = room({ host_left: true, race: { session: "race" } });
    idle.at(0, racing);
    const way = "Leave the room in the launcher to go on alone.";
    assert.equal(idle.at(4000, racing).line.text, way);
    assert.ok(idle.at(25000, racing).dialog.body.endsWith(way));
    w.ok(26000, d.key);
    const alone = w.at(300000, gone([{ id: "9", kind: "host", text: "The host has been gone for 5 minutes, so Continue works in your game again.", at: 1 }]));
    assert.equal(alone.dialog, null);
    assert.match(alone.line.text, /these days are lost/);
    w.at(310000, room());
    assert.equal(w.at(311500, room()).line.text, "The host is here again");
});

test("whatever the line says, a guest whose race stands reads the way out in it", () => {
    const way = "Leave the room in the launcher to go on alone.";
    const last = (live, over, now = 60_000) => {
        const w = watch();
        const s = room(live, over);
        w.at(0, s);
        return w.at(now, s);
    };
    const race = { session: "race" };
    const host = room({}).live.members.find((x) => x.host).id;
    const stands = [{ race: { ...race, frames_stale: true } }, { race, host_left: true }, { race: { ...race, at_lights: true } },
        { race: { ...race, paused: { by: host } } }, { race: { ...race, paused: { by: host }, stand: { by: host, why: "pause" } } }];
    const troubles = [[{}, { link: { state: "down" } }], [{ not_live: "the host's game has not started the live session" }, {}],
        [{ paused: { member: "x", name: "Bea", capability: "race.read" } }, {}]];
    for (const live of stands)
        for (const [more, over] of troubles)
            for (const now of [7000, 60_000, 300_000]) {
                const v = last({ ...live, ...more }, over, now);
                const said = JSON.stringify([live, more, now, v]);
                assert.ok(v.line, said);
                assert.equal(v.line.text, way, said);
                assert.equal(v.long, null, said);
                assert.ok(!v.dialog || v.dialog.body.endsWith(way), said);
            }
    assert.notEqual(last({ race }, { link: { state: "down" } }, 7000).line.text, way, "the host's race still comes");
    assert.notEqual(last({ race: { ...race, frames_stale: true } }, { link: { state: "closed", why: "the room closed" } }).line.text, way, "its game is free");
});

test("a room that is over says why at once and offers the way on", () => {
    const over = (why) => { const w = watch(); const s = room({}, { link: { state: "closed", why } }); w.at(0, s); return w.at(400, s).dialog; };
    assert.equal(over("the host removed you from the room").title, "The host removed you from the room");
    assert.match(over("the room closed").body, /new code/);
    assert.equal(over("some new reason").title, "The room is closed");
    const w = watch();
    const mine = asHost({}, { link: { state: "closed", why: "the room closed" } });
    w.at(0, mine);
    assert.equal(w.at(400, mine).dialog.title, "Your room is closed");
});

test("the room's code says why it is closed, and its words only when there is none", () => {
    const title = (more, why = "words this page doesn't know") => {
        const w = watch();
        const s = room({}, Object.assign({ link: { state: "closed", why } }, more));
        w.at(0, s);
        return w.at(400, s).dialog.title;
    };
    assert.equal(title({ link_code: "kicked" }), "The host removed you from the room");
    assert.equal(title({ link_code: "left" }), "You were away too long");
    assert.equal(title({ link_code: "refused", link_reason: "signed_out" }), "The launcher is signed out");
    assert.equal(title({ link_code: "refused", link_reason: "not_allowed" }), "Your account can't join this room");
    assert.equal(title({ link_code: "refused", link_reason: "banned" }), "Your account is banned");
    assert.equal(title({}, "your account is banned from the launcher"), "Your account is banned");
    assert.equal(title({}, "your Discord account no longer has multiplayer access"), "Your account can't join this room");
    assert.equal(title({ link_code: "closed" }, "the room closed"), "The room is closed");
});

test("the launcher closed: worse than anything the old state still says", () => {
    const w = watch();
    const s = room({ host_left: true }, { error: "The launcher isn't answering. Keep it open while you play in a room." });
    w.at(0, s);
    assert.equal(w.at(6000, s).line.key, "launcher:");
    assert.match(w.at(15000, s).dialog.body, /picks up this game by itself/);
});

test("nothing covers the host's own race while it runs", () => {
    const w = watch();
    const s = asHost({ race: { session: "race" } }, { error: "The launcher isn't answering." });
    w.at(0, s);
    const v = w.at(60000, s);
    assert.equal(v.dialog, null);
    assert.equal(v.line.key, "launcher:");
    const after = asHost({}, { error: "The launcher isn't answering." });
    assert.ok(w.at(60500, after).dialog, "it is said once the session is over");
});

test("joining shows its real steps, a bar only for real bytes, and never a percentage", () => {
    const w = watch();
    const step = (t, s) => { w.at(t, s); return w.at(t + 1000, s).line; };
    assert.deepEqual([step(0, room(null, { live: null, link: { state: "connecting" } }))].map((l) => [l.text, l.step, l.value]), [["Connecting to the room", 0, null]]);
    let l = step(2000, room({ not_live: "the host's game hasn't started the room's live session yet" }));
    assert.deepEqual([l.text, l.step], ["Waiting for Ari's game", 1]);
    const taking = room({ not_live: "this game is taking the host's career" });
    l = step(4000, taking);
    assert.deepEqual([l.text, l.step, l.value], ["Opening the host's career", 2, null]);
    l = step(6000, Object.assign({}, taking, { transfer: { got: 1, total: 4 } }));
    assert.equal(l.value, 0.25);
    assert.doesNotMatch(JSON.stringify(plain(m.TEXTS)), /%|percent/);
    w.at(8000, taking);
    assert.match(w.at(4000 + 91000, taking).line.text, /Keep the game open/);
    const stuck = w.at(4000 + 241000, taking);
    assert.match(stuck.line.text, /too long|press Play/);
    assert.equal(stuck.dialog, null);
    assert.match(w.at(4000 + 262000, taking).dialog.body, /press Play/);
    w.at(270000, room());
    assert.equal(w.at(271200, room()).line.text, "You're in");
});

test("a session that has not started never tells the player to quit at once", () => {
    const guest = watch();
    const wait = room({ not_live: "the host's game has not started the live session" });
    guest.at(0, wait);
    assert.equal(guest.at(60000, wait).line.text, "Waiting for Ari's game");
    assert.equal(guest.at(600000, wait).dialog, null);
    const host = watch();
    const mine = asHost({ not_live: "the live session has not started" });
    host.at(0, mine);
    assert.equal(host.at(1000, mine).line.text, "The room opens in a moment");
    assert.equal(host.at(91000, mine).dialog, null);
    assert.equal(host.at(111000, mine).dialog.title, "Your game isn't in the room yet");
});

test("a game that can't do live weekends", () => {
    const show = (s, t = 4000) => { const w = watch(); w.at(0, s); return w.at(t, s); };
    const lacking = (me) => ({ members: [member("a", "Ari", { host: true, live: { missing: me === "a" ? ["race.puppet"] : [] } }), member("b", "Bea", { live: { missing: me === "b" ? ["race.control", "race.puppet"] : [] } })] });
    assert.match(show(room(lacking("b"))).dialog.body, /days between work as usual/);
    assert.match(show(asHost(lacking("a"))).dialog.body, /You race the weekends/);
    assert.equal(show(room(lacking("a"))).line.text, "Ari's game can't show it");
    const w = watch();
    const other = asHost(lacking("b"));
    w.at(0, other);
    assert.equal(w.at(2000, other).line.text, "Bea's game can't show it");
    assert.equal(w.at(2000, other).dialog, null);
    assert.deepEqual(w.at(17000, other), { line: null, dialog: null, due: null }, "said once, not all season");
    const behind = (why) => show(room({ not_live: why })).line.text;
    assert.equal(behind("the host is in Qualifying, and your game is still at Practice 1. Simulate it in your game and go on"), "Simulate Practice 1");
    assert.equal(behind("the host is through with the sprint. Simulate it in your game to go on"), "Simulate the sprint");
    assert.match(behind("the host is through with <b>x</b>. Simulate it in your game to go on"), /Simulate this session/);
    const none = room({ members: [member("a", "Ari", { host: true }), member("b", "Bea", { live: { missing: ["career.live", "race.puppet"] } })] });
    assert.equal(show(none).dialog.key, "blocked:version");
    assert.equal(show(room({ not_live: "your version of F1 Manager 2024 can't show live sessions yet. The host is racing the weekend now" })).dialog.key, "no_live:version");
    assert.equal(show(room({ not_live: "live sessions are off in your game until you start it again. The host is racing the weekend now" })).dialog.key, "no_live:live_off");
    assert.equal(show(room({ blocked: "conflicting mod X" })).dialog.key, "blocked:other_mod");
});

test("the room waits for a player: the host can go on without them, a guest just waits", () => {
    const paused = { paused: { member: "b", name: "Bea", capability: "race.read" } };
    const w = watch();
    w.at(0, asHost(paused));
    const v = w.at(25000, asHost(paused));
    assert.equal(v.dialog.without, "b");
    assert.equal(v.line.text, "Waiting for Bea");
    assert.match(v.dialog.body, /can't read the race yet/);
    const g = watch();
    const other = { paused: { member: "c", name: "Cy", capability: "new.thing" } };
    g.at(0, room(other));
    assert.equal(g.at(25000, room(other)).dialog.without, null);
});

test("a long player name is cut, never replaced", () => {
    const name = "Bartholomew-Maximilian von Testenburg";
    const w = watch();
    const s = room({ paused: { member: "c", name, capability: "race.read" } });
    w.at(0, s);
    assert.equal(w.at(4000, s).line.text, "Waiting for Bartholomew-Maxim...");
    const o = watch();
    const other = room({ members: [member("a", "Ari", { host: true }), member("b", "Bea"), member("c", name, { live: { missing: ["race.puppet"] } })] });
    o.at(0, other);
    assert.equal(o.at(2000, other).line.text, "Bartholo...'s game can't show it");
});

test("an addon difference names the addons", () => {
    const w = watch();
    const s = room({}, { addons: { missing: [1, 2, 3, 4, 5].map((n) => ({ id: "x." + n, name: "Pack [" + n + "]", version: "1.0.0" })), other: [] } });
    w.at(0, s);
    assert.match(w.at(1500, s).dialog.body, /^Missing here: Pack 1, Pack 2, Pack 3 and 2 more\. Close the game/);
});

test("a career that did not open says so at the main menu", () => {
    const w = watch();
    const s = room(null, { live: null, launch: { state: "failed", step: "save", why: "the new career did not save into a slot" } });
    w.at(0, s);
    assert.equal(w.at(500, s).dialog.key, "launch:save");
});

test("the host's race pictures: quiet, left and live switched off", () => {
    const race = room({ race: { session: "race" } });
    const key = (feed, s = race) => { const w = watch(); w.at(0, s, feed); return w.at(4000, s, feed).line?.key ?? null; };
    assert.equal(key({ state: "showing", quiet: true }), "quiet:");
    assert.equal(key({ state: "showing", quiet: false }), null);
    assert.equal(key({ state: "holding", left: true }), "room_gone:");
    assert.equal(key({ state: "failed", why: "live is off until the game starts again: x" }), "no_live:live_off");
    assert.equal(key({ state: "showing", quiet: true }, room({ race: { session: "race", paused: { by: "a" } } })), null, "the race's own line says who paused");
    assert.equal(key({ state: "showing", quiet: true }, room({ race: { session: "race", frames_stale: true } })), null, "and that nothing comes");
    assert.equal(key({ state: "showing", quiet: true }, asHost({ race: { session: "race" } })), null);
});

test("no dialog on a loading screen, and it opens when a screen is there", () => {
    const w = watch();
    const s = room({}, { link: { state: "closed", why: "the room closed" } });
    w.at(0, s, null, "open", false);
    assert.equal(w.at(5000, s, null, "open", false).dialog, null);
    assert.ok(w.at(6000, s).dialog);
});

function stage(first, dialog = true) {
    m.OPTIONS.dialog = dialog;
    log.length = 0;
    clock.t = 0;
    let state = first;
    const timers = new Set();
    const watchers = new Set();
    const handles = new Set();
    const mounts = {};
    const listeners = {};
    const warned = [];
    const acts = [];
    const handle = (extra) => { const x = Object.assign({ remove: () => handles.delete(x) }, extra); handles.add(x); return x; };
    const on = (name, fn) => { listeners[name] = fn; return handle(); };
    const std = {
        ui: { mount: (area, C, props, options) => {
            const entry = { C, props, options, updates: 0, node: {} };
            mounts[area] = entry;
            return handle({ update: (p) => {
                entry.updates += 1;
                const had = !!entry.props.line;
                entry.props = Object.assign({}, entry.props, p);
                if (area === "screen.top" && had !== !!entry.props.line)
                    entry.props.lineRef(entry.props.line ? entry.node : null);
            } });
        } },
        after: (ms, fn) => { const t = { at: clock.t + ms, fn, remove: () => timers.delete(t) }; timers.add(t); return t; },
        events: { on }, native: { state: "open", on },
        screen: { view: "TeamManagement", is: (id) => id === "hub" },
        log: { warn: (x) => warned.push(x) },
        game: { require: (id) => Promise.resolve(/HorizontalDialogBox/.test(id) ? { ModalHorizontalDialogBox: "Box" }
            : /DialogTypes/.test(id) ? { EDialogStatus: { DialogNegative: 1, DialogNeutral: 0 } } : { VoltaLayerPriority: { DialogBox: 10 } }) },
    };
    const store = { get: () => state, watch: (sel, fn) => { const w = () => fn(sel(state)); watchers.add(w); return () => watchers.delete(w); } };
    const act = { advance: (a) => { acts.push(a); return Promise.resolve({ ok: true, reason: null }); } };
    const undo = link.mount(std, store, act);
    return {
        mounts, timers, watchers, handles, listeners, warned, acts, undo, std,
        set: (s) => { state = s; watchers.forEach((w) => w()); },
        run: (ms) => {
            const end = clock.t + ms;
            for (;;) {
                const next = [...timers].filter((t) => t.at <= end).sort((a, b) => a.at - b.at)[0];
                if (!next) break;
                clock.t = next.at;
                timers.delete(next);
                next.fn();
            }
            clock.t = end;
        },
        line: () => mounts["screen.top"].props.line,
        dialog: () => { const e = mounts.screen; if (!e) return null; const box = e.C(e.props); assert.equal(box.type, "div", "one lasting element, so that the core can take the box down"); return e.props.dialog ? box.kids[0] : null; },
    };
}

test("mounted: the dialog opens, closes with its own animation, and the line takes over", async () => {
    const s = stage(room());
    await new Promise(setImmediate);
    assert.equal(s.timers.size, 0, "a healthy room runs no timer");
    s.set(room({ host_left: true }));
    s.run(4000);
    assert.equal(s.line().id, "host_left");
    assert.ok(log.includes("enter connection-lost"));
    s.run(21200);
    assert.equal(s.dialog().type, "Box");
    assert.equal(s.dialog().props.showDialog, true);
    assert.equal(s.line(), null, "the line makes room for the dialog");
    s.dialog().props.defaultButtons[0].onSelect();
    assert.equal(s.dialog().props.showDialog, false);
    assert.equal(s.line().id, "host_left");
    s.dialog().props.onCloseAnimationFinished();
    assert.equal(s.dialog(), null);
    s.set(room());
    s.run(10000);
    assert.equal(s.line(), null);
    assert.equal(s.timers.size, 0);
    s.undo();
});

test("mounted: a dialog closes by itself when the problem is over", async () => {
    const s = stage(room({ host_left: true }));
    await new Promise(setImmediate);
    s.run(26000);
    assert.ok(s.dialog());
    s.set(room());
    s.run(1600);
    assert.equal(s.dialog().props.showDialog, false);
    s.run(1000);
    assert.equal(s.dialog(), null, "also when the game's animation never reports its end");
    s.undo();
});

test("mounted: the host's button goes on without the player", async () => {
    const s = stage(asHost({ paused: { member: "b", name: "Bea", capability: "race.read" } }));
    await new Promise(setImmediate);
    s.run(25000);
    const b = s.dialog().props.defaultButtons;
    assert.deepEqual(plain(b.map((x) => x.label)), ["Go on without Bea", "Wait"]);
    b[0].onSelect();
    b[0].onSelect();
    assert.deepEqual(plain(s.acts), [{ without: ["b"] }], "pressed twice, sent once");
    s.undo();
});

test("mounted: an unknown reason is in the log once and never on screen", async () => {
    const s = stage(room({ blocked: "xyzzy 0x1234" }));
    await new Promise(setImmediate);
    s.run(10000);
    s.set(room({ blocked: "xyzzy 0x1234", day: { date: "2024-03-02" } }));
    s.run(1000);
    assert.equal(s.warned.filter((x) => x.includes("xyzzy")).length, 1);
    assert.doesNotMatch(JSON.stringify([s.line(), s.dialog()?.props.description]), /xyzzy/);
    s.undo();
});

test("the dialog is off as shipped", () => assert.equal(shipped, false));

test("mounted without the dialog: nothing takes input, the line says what to do and stays", async () => {
    const cases = [
        [room({}, { link: { state: "closed", why: "the room closed" } }), /Ask the host for the new code/],
        [room({ host_left: true }), /^You can keep working$/],
        [room({ blocked: "xyzzy" }), /^Close the game, press Play again$/],
        [room({ not_live: "something new" }), /press Play again$/],
        [asHost({ paused: { member: "b", name: "Bea", capability: "race.read" } }), /^It goes on when they are back$/],
    ];
    for (const [state, words] of cases) {
        const s = stage(state, false);
        const asked = [];
        s.std.game.require = (id) => { asked.push(id); return Promise.resolve({}); };
        await new Promise(setImmediate);
        s.run(30000);
        assert.deepEqual(Object.keys(s.mounts), ["screen.top"]);
        assert.match(s.mounts["screen.top"].props.long, words);
        s.run(3600000);
        assert.match(s.mounts["screen.top"].props.long, words, "it stays");
        assert.equal(s.timers.size, 0);
        s.undo();
        assert.equal(s.handles.size, 0);
    }
});

test("mounted: when the dialog can't be loaded the line says what to do", () => {
    const s = stage(room({}, { link: { state: "closed", why: "the room closed" } }));
    s.run(500);
    assert.equal(s.dialog(), null);
    assert.deepEqual([s.line().head, s.line().text, s.mounts["screen.top"].props.long], ["Room closed", "Your save stays here", null], "what happened can be read first");
    s.run(6000);
    assert.equal(s.mounts["screen.top"].props.long, "Ask the host for the new code");
    s.undo();
});

test("leaving the room removes everything, whatever is on screen", async () => {
    for (const wait of [0, 1000, 5000, 25500]) {
        const s = stage(room({ host_left: true }));
        await new Promise(setImmediate);
        s.run(wait);
        s.undo();
        assert.deepEqual([s.timers.size, s.watchers.size, s.handles.size], [0, 0, 0], "after " + wait);
        assert.equal(log.filter((x) => x === "release").length, 1);
        const before = s.mounts["screen.top"].updates;
        s.listeners.connection({ state: "down" });
        s.listeners.screen({ id: "hub" });
        s.run(20000);
        assert.equal(s.mounts["screen.top"].updates, before);
        assert.equal(s.timers.size, 0);
    }
});

function band() {
    const watchers = new Set();
    const b = { up: false, watch: (fn) => { watchers.add(fn); return () => watchers.delete(fn); } };
    return { b, watchers, set: (up) => { b.up = up; watchers.forEach((fn) => fn()); } };
}

test("while the weekend's band explains it, the line is quiet; without the band it speaks", async () => {
    for (const state of [room({ host_left: true }), room({ not_live: "the host's game has not started the live session" }),
        room({ paused: { member: "c", name: "Cy", capability: "race.read" } })]) {
        const b = band();
        link.hear(b.b);
        b.set(true);
        const s = stage(state);
        await new Promise(setImmediate);
        s.run(40000);
        assert.deepEqual([s.line(), s.dialog()], [null, null]);
        b.set(false);
        assert.equal(s.line(), null, "not in the same moment");
        s.run(700);
        assert.ok(s.line() || s.dialog());
        b.set(true);
        s.run(1500);
        assert.deepEqual([s.line(), s.dialog()], [null, null]);
        link.hear(null);
        s.run(700);
        assert.ok(s.line() || s.dialog(), "the band's module failed or is off");
        assert.equal(b.watchers.size, 0);
        s.undo();
        assert.equal(s.timers.size, 0);
    }
});

test("the band does not silence what it can't explain, and the host still gets the button", async () => {
    const b = band();
    link.hear(b.b);
    b.set(true);
    const lost = stage(room({ host_left: true }, { link: { state: "down" } }));
    lost.run(5000);
    assert.equal(lost.line().id, "lost");
    lost.undo();
    const s = stage(asHost({ paused: { member: "b", name: "Bea", capability: "race.read" } }));
    await new Promise(setImmediate);
    s.run(24000);
    assert.equal(s.line(), null);
    s.run(2000);
    assert.equal(s.dialog().props.title, "Go on without Bea?");
    assert.doesNotMatch(s.dialog().props.description, /can't/);
    s.dialog().props.defaultButtons[1].onSelect();
    s.run(2000);
    assert.deepEqual([s.line(), s.dialog()], [null, null]);
    b.set(false);
    s.run(1000);
    assert.equal(s.line().id, "paused");
    assert.equal(s.dialog(), null, "answered once is answered");
    s.undo();
    link.hear(null);
});

test("on the race screen the line stands under the place of the game's banner", () => {
    const s = stage(room({ host_left: true }), false);
    s.run(5000);
    assert.equal(s.mounts["screen.top"].props.low, false);
    s.std.screen.current = "weekend";
    s.listeners.screen({ id: "weekend" });
    assert.equal(s.mounts["screen.top"].props.low, true);
    s.undo();
});

test("in the race a red flag goes before all but real trouble, and only trouble stands over a page or with the screens hidden", () => {
    const race = (state) => {
        const s = stage(state, false);
        s.std.screen = { view: "RaceWeekend", current: "weekend", is: (id) => id === "weekend" };
        s.listeners.screen({ id: "weekend" });
        s.run(5000);
        s.poll = () => { s.listeners.poll(); s.run(LEAVE); };
        return s;
    };
    const LEAVE = 1000;
    try {
        const mild = race(room({ not_live: "the host's game has not started the live session" }));
        assert.ok(mild.line());
        assert.equal(place.claimed("note"), true, "so the page's own line waits");
        place.claim("strip", "must");
        mild.poll();
        assert.equal(mild.line(), null);
        place.claim("strip", "trouble");
        mild.poll();
        assert.equal(mild.line(), null, "the page's own trouble goes first too");
        place.claim("strip", null);
        mild.poll();
        assert.ok(mild.line());
        for (const cls of [".DataViewContent_root", ".StrategyView_root", ".NotificationsContainer_root.hideUI"]) {
            onScreen.add(cls);
            mild.poll();
            assert.equal(mild.line(), null, cls);
            onScreen.clear();
            mild.poll();
            assert.ok(mild.line());
        }
        mild.undo();
        assert.equal(place.claimed("note"), false);

        const hard = race(room({}, { link: { state: "down" } }));
        assert.equal(hard.line().id, "lost");
        assert.equal(place.claimed("trouble"), true);
        place.claim("strip", "must");
        hard.poll();
        assert.equal(hard.line().id, "lost");
        onScreen.add(".NotificationsContainer_root.hideUI");
        hard.poll();
        assert.equal(hard.line().id, "lost");
        onScreen.clear();
        onScreen.add(".DataViewContent_root");
        hard.poll();
        assert.deepEqual([hard.line().id, hard.mounts["screen.top"].props.page, hard.mounts["screen.top"].props.low], ["lost", true, false]);
        onScreen.add(".Notification_root");
        hard.poll();
        assert.equal(hard.line(), null, "a toast of the game has that place");
        onScreen.delete(".Notification_root");
        hard.poll();
        assert.equal(hard.line().id, "lost");
        hard.undo();
        assert.equal(place.claimed("trouble"), false);

        place.claim("strip", "must");
        const hub = stage(room({ not_live: "the host's game has not started the live session" }), false);
        hub.run(5000);
        assert.ok(hub.line(), "outside the race weekend nothing of a race counts");
        hub.undo();
    } finally {
        onScreen.clear();
        place.claim("strip", null);
    }
});

test("a lost connection doesn't wait for the end of a pause, and a weak one leaves the pause its place", () => {
    const slow = slowRoom();
    const s = stage(slow, false);
    s.std.screen = { view: "RaceWeekend", current: "weekend", is: (id) => id === "weekend" };
    const poll = (ms) => { s.run(ms); s.listeners.poll(); s.run(1000); };
    try {
        s.listeners.screen({ id: "weekend" });
        place.claim("strip", "line");
        poll(30000);
        assert.equal(s.line(), null);
        assert.deepEqual(["trouble", "note"].map((what) => place.claimed(what)), [false, false]);
        s.set({ ...slow, link: { state: "down" } });
        poll(5000);
        assert.equal(s.line().id, "lost");
    } finally {
        place.claim("strip", null);
        s.undo();
    }
});

test("the line is the kit's banner, and still speaks when the game's banner style is missing", () => {
    const s = stage(room({ not_live: "the host's game has not started the live session" }), false);
    s.run(2000);
    const draw = () => { const e = s.mounts["screen.top"]; return plain(e.C(e.props)); };
    assert.match(JSON.stringify(draw()), /f1m-link-own.*Joining.*Waiting for Ari's game/, "a kit without the banner");
    let got = null;
    kit.Banner = (props) => { got = props; return { type: "Banner", props, kids: [] }; };
    try {
        assert.doesNotMatch(JSON.stringify(draw()), /f1m-link-own/);
        assert.deepEqual([got.title, got.text, got.tone, got.at, got.of], ["Joining", "Waiting for Ari's game", "live", 1, 3]);
        kit.Banner = () => null;
        assert.match(JSON.stringify(draw()), /f1m-link-own.*Joining/);
    } finally {
        delete kit.Banner;
        s.undo();
    }
});

test("a player's name can't put HTML or a game text key into the dialog's title", async () => {
    const s = stage(asHost({ paused: { member: "b", name: "[KEY]<b>A&lt;b", capability: "race.read" } }));
    await new Promise(setImmediate);
    s.run(25000);
    assert.equal(s.dialog().props.title, "The room waits for KEYbA&amp;lt;b");
    kit.model = { richText: (x) => "safe:" + x };
    try {
        assert.equal(s.dialog().props.title, "safe:The room waits for KEYbA&lt;b");
    } finally {
        delete kit.model;
        s.undo();
    }
});

test("the dialog's title, text and buttons take the kit's fonts for other alphabets", async () => {
    const s = stage(asHost({ paused: { member: "b", name: "Привет", capability: "race.read" } }));
    await new Promise(setImmediate);
    s.run(25000);
    const read = [];
    kit.model = { richText: (x) => { read.push(x); return x; }, gameText: (x) => { read.push(x); return "ignored"; } };
    try {
        const box = s.dialog().props;
        assert.equal(box.modifiers, "mp-names");
        assert.deepEqual(plain(box.defaultButtons.map((b) => [b.label, b.modifiers])), [["Go on without Привет", "mp-names"], ["Wait", "mp-names"]]);
        assert.deepEqual(read.sort(), [box.title, box.description, "Привет"].sort());
    } finally {
        delete kit.model;
        s.undo();
    }
});
