import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const mp = path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer/mp");
const source = fs.readFileSync(path.join(mp, "teams.js"), "utf8");
const plain = (v) => JSON.parse(JSON.stringify(v));
const tick = () => new Promise((r) => setImmediate(r));

function world() {
    const w = { data: [], teams: null };
    vm.runInNewContext(source, { define: (_d, f) => { w.teams = f(); }, Promise });
    w.std = {
        game: {
            require: (id) => Promise.resolve(id.endsWith("LocalisationUtil")
                ? { teamName: (t) => (t === 32 ? "Swift Racing" : "[TEAM_" + t + "]") }
                : { translate: (k) => ({ "[TEAM_1]": "Ferrari", "[TEAM_8]": "RB" })[k] || k }),
            data: {
                watch: (context, prop, fn) => {
                    const it = { key: context.join(".") + "." + prop, fn };
                    w.data.push(it);
                    return { remove: () => { w.data = w.data.filter((d) => d !== it); } };
                },
            },
        },
    };
    w.tell = (key, value) => w.data.filter((d) => d.key === key).forEach((d) => d.fn(value));
    return w;
}

const man = (id, name, team, more) => ({ id, name, team, host: false, connected: true, ...more });
const room = (members, more) => ({ room: { code: "ABC", team_names: { 1: "Ferrari", 8: "AlphaTauri" } }, live: { me: "a", members }, ...more });
const ana = man("a", "Ana", 1, { host: true });
const ben = man("b", "Ben", 7);

const { model } = world().teams;
const diff = (a, b) => plain(model.changes(model.seats(room(a)), model.seats(room(b))));
const say = (change) => plain(model.wording(change, (t) => ({ 1: "Ferrari", 7: "Haas", 9: "Sauber" })[t]));

test("the host comes first, then the room's order, and only the ten teams nobody runs are free", () => {
    const g = plain(model.grid(model.seats(room([ben, ana, man("c", "Cal", null), man("d", "Dee", null, { spectator: true })]))));
    assert.deepEqual(g.seated.map((m) => m.name), ["Ana", "Ben"]);
    assert.deepEqual(g.unseated.map((m) => m.name), ["Cal"]);
    assert.deepEqual(g.watching.map((m) => m.name), ["Dee"]);
    assert.deepEqual(g.free, [2, 3, 4, 5, 6, 8, 9, 10]);
});

test("a spectator holds no team, whatever number the room gives", () => {
    assert.equal(model.seats(room([man("d", "Dee", -1, { spectator: true })])).members[0].team, null);
    assert.equal(model.seats(room([man("d", "Dee", 4, { spectator: true })])).members[0].team, null);
});

test("no room, no live list, a first read and another room are no change", () => {
    assert.equal(model.seats(null), null);
    assert.equal(model.seats({ room: { code: "ABC" }, live: null }), null);
    assert.deepEqual(plain(model.changes(null, model.seats(room([ana])))), []);
    const other = room([ana, ben]);
    other.room.code = "XYZ";
    assert.deepEqual(plain(model.changes(model.seats(room([ana])), model.seats(other))), []);
    assert.deepEqual(diff([ana, ben], [{ ...ana, connected: false }, { ...ben, ready: true }]), []);
});

test("a team is taken by a new player and by one who had none", () => {
    for (const before of [[ana], [ana, man("b", "Ben", null)]]) {
        const [c, ...more] = diff(before, [ana, ben]);
        assert.equal(more.length, 0);
        assert.equal(c.kind, "taken");
        assert.deepEqual(say(c), { title: "Ben runs Haas", sub: null });
    }
});

test("a player who changes team says what they ran and that it is free", () => {
    const got = diff([ana, ben], [ana, { ...ben, team: 9 }]);
    assert.equal(got.length, 1);
    assert.deepEqual(say(got[0]), { title: "Ben runs Sauber", sub: "Ben ran Haas before. That team is free now." });
});

test("a team that passes from one player to another is one change, not a free team and a new player", () => {
    const got = diff([ana, ben], [ana, man("c", "Cal", 7)]);
    assert.equal(got.length, 1);
    assert.deepEqual(say(got[0]), { title: "Cal runs Haas", sub: "Ben ran it before." });
    assert.equal(diff([ana, ben], [{ ...ana, team: 7 }, { ...ben, team: 1 }]).length, 2, "a swap is two");
});

test("a player who leaves frees their team", () => {
    const got = diff([ana, ben], [ana]);
    assert.equal(got.length, 1);
    assert.deepEqual(say(got[0]), { title: "Haas is free", sub: "Ben left the room." });
});

test("your own change speaks to you", () => {
    assert.deepEqual(say(diff([ben], [ben, ana])[0]), { title: "You run Ferrari", sub: null });
});

test("a team has the game's name, not the career database's older one", () => {
    const game = { team: (t) => ({ 8: "RB", 32: "Swift Racing", 9: "[TEAM_9]" })[t] };
    assert.equal(model.teamName({ 8: "AlphaTauri" }, 8, game), "RB");
    assert.equal(model.teamName({ 8: "AlphaTauri" }, 8, null), "AlphaTauri");
    assert.equal(model.teamName({ 9: "Sauber" }, 9, game), "Sauber", "a key the game can't translate is not shown");
    assert.equal(model.teamName({ 32: "CustomTeam" }, 32, null), "Created team");
    assert.equal(model.teamName({ 32: "CustomTeam" }, 32, game), "Swift Racing");
    assert.equal(model.teamName(null, 5, null), "Team 5");
});

test("other screens get the game's team names", async () => {
    const w = world();
    let ready = 0;
    const words = w.teams.model.words(w.std, () => { ready += 1; });
    assert.equal(words.team(8), null, "not known yet");
    await tick();
    assert.equal(ready, 1);
    assert.equal(w.teams.model.teamName({ 8: "AlphaTauri" }, 8, words), "RB");
});

test("before the career plays, the room's own list says who picked what", () => {
    const state = { room: { code: "ABC", user: "a", members: [{ user: "a", name: "Ana", host: true, team: 1 }, { user: "b", name: "Ben", team: null }] }, live: null };
    const got = model.seats(state);
    assert.deepEqual(plain(got.members.map((m) => [m.id, m.team, m.away])), [["a", 1, false], ["b", null, false]]);
    assert.equal(got.me, "a");
    assert.deepEqual(plain(model.changes(got, model.seats(room([ana, ben])))).map((c) => c.kind), ["taken"], "the move to the live list is no change by itself");
});

test("the drivers are those the game names, none is made up, and a team nobody runs is let go", () => {
    const w = world();
    let redraws = 0;
    const cars = w.teams.model.lineups(w.std, () => { redraws += 1; });
    cars.follow([1, 7]);
    assert.deepEqual(plain(cars.of(1).map((n) => n === undefined)), [true, true]);
    w.tell("Teams.TeamsList.1.driver1ID", 12);
    w.tell("Teams.TeamsList.1.driver2ID", -1);
    w.tell("Staff.12.lastName", "Leclerc");
    assert.deepEqual(plain(cars.of(1)), ["Leclerc", null]);
    assert.ok(redraws > 0);
    w.tell("Teams.TeamsList.1.driver1ID", 13);
    assert.equal(cars.of(1)[0], undefined, "the old driver goes with the seat");
    assert.ok(!w.data.some((d) => d.key === "Staff.12.lastName"));
    cars.follow([1]);
    assert.ok(!w.data.some((d) => d.key.startsWith("Teams.TeamsList.7.")));
    cars.stop();
    assert.equal(w.data.length, 0);
});
