import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";
import { nativeModule } from "./native-module.mjs";

const dir = path.join(path.dirname(fileURLToPath(import.meta.url)), "../ui/swofty/addons/swofty.f1m-multiplayer/mp");
const source = fs.readFileSync(path.join(dir, "live.js"), "utf8");
const css = fs.readFileSync(path.join(dir, "live.css"), "utf8");
const plain = (v) => JSON.parse(JSON.stringify(v));

const h = (type, props, ...children) => ({ type, nodeName: type, props: props || {}, children: children.flat(Infinity).filter((c) => c !== null && c !== undefined && typeof c !== "boolean") });
const words = (n) => n === null ? "" : typeof n === "object" ? n.children.map(words).filter(Boolean).join(" ") : String(n);
const find = (n, name) => {
    if (!n || typeof n !== "object")
        return null;
    if (String(n.props.className || "").split(" ").includes(name))
        return n;
    return n.children.reduce((hit, c) => hit || find(c, name), null);
};

function lane(document = {}, clock = { now: 0 }) {
    const used = { kit: 0, moves: [], read: [] };
    const Kit = { h: (...a) => { used.read.push(...a.slice(2).flat(Infinity)); return h(...a); }, use: () => { used.kit += 1; return () => { used.kit -= 1; }; }, cls: (...a) => a.filter(Boolean).join(" "), teamVar: (t) => "var(--team" + t + ")" };
    const Motion = { enter: (el, kind) => { used.moves.push(kind); }, stop: (el) => { used.moves.push(el ? "stop" : "stop all"); } };
    let m = null;
    vm.runInNewContext(source, { define: (_d, f) => { m = f(Kit, Motion, nativeModule()); }, document, Date: { now: () => clock.now }, Promise });
    return { m, used };
}

const { model } = lane().m;

const ANNA = { id: "a", name: "Anna", team: 1, host: true, connected: true };
const BEN = { id: "b", name: "Ben", team: 4, connected: true };
const CLEO = { id: "c", name: "Cleo", spectator: true, team: 5, connected: true };
const room = (race, more) => ({ room: { code: "x" }, live: Object.assign({ me: "b", members: [ANNA, BEN, CLEO], race: Object.assign({ session: "Race", rate: 4 }, race) }, more) });
const car = (carId, teamId, position, more) => Object.assign({ carId, driverId: carId + 100, teamId, position, lap: 5, inPit: false, inGarage: false, finished: false, status: "running", driver: { code: "C" + carId } }, more);
const session = (more) => Object.assign({ stageName: "Race", kind: "race", state: "active", inSession: true, raceTime: 100, safetyCar: false, vsc: false, redFlag: false, fastestLap: null, paused: false }, more);
const OWNERS = { 1: { id: "a", name: "Anna" }, 4: { id: "b", name: "Ben", me: true } };

function run(steps, rate = 1) {
    const moments = model.createMoments();
    const seen = [];
    steps.forEach(([now, cars, s]) => {
        const m = moments.step(now, { cars, session: session(s), owners: OWNERS, rate });
        if (m && seen.at(-1) !== m)
            seen.push(m);
    });
    return seen.map((m) => m.name + ": " + m.text);
}
const over = (from, to, cars, s) => {
    const out = [];
    for (let t = from; t < to; t += 250)
        out.push([t, typeof cars === "function" ? cars(t) : cars, s]);
    return out;
};

test("only players with a team own cars, never spectators", () => {
    assert.deepEqual(plain(model.owners(room())), { 1: { id: "a", name: "Anna", me: false, away: false }, 4: { id: "b", name: "Ben", me: true, away: false } });
    assert.deepEqual(plain(model.owners({ room: null, live: null })), {});
});

test("the line says who races and watches and whose race it is, and leaves the speed to the speed control", () => {
    const s = model.status(room({ rate_by: { member: "a" }, showing: { shows: true } }), "race");
    assert.equal(s.title, "Shared race");
    assert.deepEqual([s.rate, s.by], [undefined, undefined]);
    assert.equal(s.people, "You and Anna race. Cleo watches");
    assert.equal(s.sees.text, "You see the host's race live");
    assert.equal(model.status(room({ rate_by: { member: "b" }, showing: { shows: true } }), "race").sees.text, "You see the host's race live");
    assert.equal(model.status(room({ showing: { shows: true }, frames_stale: true }), "practice").sees.text, "Waiting for the host's game");
    assert.equal(model.status(room({}, { me: "a" }), "race").sees.text, "Your game runs it");
});

test("a guest whose game is laps behind the host's race reads how many, and not that it is live", () => {
    const text = (behind, more) => model.status(room({ showing: { shows: true }, behind, ...more }), "race").sees.text;
    assert.equal(text(3), "Catching up, 3 laps behind");
    assert.equal(text(1), "Catching up, 1 lap behind");
    assert.equal(text(null), "You see the host's race live");
    assert.equal(text(undefined), "You see the host's race live", "a room module that doesn't say");
    assert.equal(text(3, { frames_stale: true }), "Waiting for the host's game");
});

test("what the room doesn't send is left out instead of guessed", () => {
    const s = model.status(room({ rate: null }), "race");
    assert.equal(s.sees.text, "The host's game runs it");
    assert.equal(model.status(room({ gate: {} }), "race"), null);
    assert.equal(model.status({ room: null, live: null }, "race"), null);
});

test("a game that isn't showing the host's race says so and gets no moments", () => {
    assert.equal(model.status(room({}, { not_live: "why" }), "race").sees.on, false);
    assert.equal(model.status(room({ showing: { shows: false } }), "race").sees.on, false);
    assert.equal(model.status(room({ showing: { shows: true }, frames_stale: true }, { not_live: "the host has not finished the race yet" }), "race").sees.text, "Waiting for the host's game", "it keeps the last picture");
});

test("a place counts once it has settled, and other cars never count", () => {
    const steps = [[0, [car(1, 1, 5), car(9, 7, 3)]], ...over(250, 3000, [car(1, 1, 3), car(9, 7, 5)])];
    assert.deepEqual(run(steps), ["Anna: C1 gains 2 places, now P3"]);
    assert.deepEqual(run([[0, [car(1, 1, 5)]], [250, [car(1, 1, 4)]], ...over(500, 5000, [car(1, 1, 5)])]), []);
});

test("a car that changes places all the time still gets its moment, with the place it holds", () => {
    const churn = over(250, 12000, (t) => [car(1, 1, t % 500 ? 4 : 3)]);
    const said = run([[0, [car(1, 1, 8)]], ...churn], 16);
    assert.ok(said.length >= 1);
    assert.match(said[0], /^Anna: C1 gains [45] places, now P[34]$/);
});

test("one moment at a time with a pause between, the most important first", () => {
    const moments = model.createMoments();
    const at = (t, cars, s) => moments.step(t, { cars, session: session(s), owners: OWNERS, rate: 16 });
    at(0, [car(1, 1, 5), car(2, 4, 8)]);
    const both = [car(1, 1, 5, { inPit: true }), car(2, 4, 8, { status: "dnf" })];
    const first = at(250, both);
    assert.equal(first.text, "C2 is out");
    assert.equal(first.name, "You");
    assert.equal(at(3000, both), first);
    assert.equal(at(3100, both), null, "quiet after a moment");
    assert.equal(at(5900, both), null);
    assert.equal(at(6100, both).text, "C1 pits from P5");
});

test("a safety car is calm: no places, stops or fastest laps, a retirement still shows", () => {
    const sc = { safetyCar: true };
    assert.deepEqual(run([[0, [car(1, 1, 5)], sc], ...over(250, 4000, [car(1, 1, 2, { inPit: true })], sc)]), []);
    assert.deepEqual(run([[0, [car(1, 1, 5)], sc], ...over(250, 4000, [car(1, 1, 2)], sc), ...over(4000, 9000, [car(1, 1, 2)])]), [], "places from the safety car aren't told afterwards");
    assert.deepEqual(run([[0, [car(1, 1, 5)], sc], [250, [car(1, 1, 5, { status: "dnf" })], sc]]), ["Anna: C1 is out"]);
});

test("a stop is one moment, not a stop and lost places", () => {
    const inPit = over(250, 2000, [car(1, 1, 9, { inPit: true })]);
    assert.deepEqual(run([[0, [car(1, 1, 3)]], ...inPit, ...over(2000, 12000, [car(1, 1, 9)])]), ["Anna: C1 pits from P3"]);
});

test("a fastest lap counts when it is new, not when the player joins", () => {
    const f = (time) => ({ fastestLap: { driverId: 101, time } });
    assert.deepEqual(run([[0, [car(1, 1, 3)], f(92.5)], [250, [car(1, 1, 3)], f(92.5)]]), []);
    assert.deepEqual(run([[0, [car(1, 1, 3)], f(92.5)], [250, [car(1, 1, 3)], f(92.417)]]), ["Anna: C1 sets the fastest lap, 1:32.417"]);
    assert.equal(model.lapTime(59.9996), "1:00.000");
    assert.equal(model.lapTime(61.05), "1:01.050");
});

test("a new session, a jump back in time and the finish start from nothing", () => {
    const before = [[0, [car(1, 1, 9)]]];
    assert.deepEqual(run([...before, ...over(250, 5000, [car(1, 1, 1)], { stageName: "Sprint", kind: "sprint" })]), []);
    assert.deepEqual(run([...before, ...over(250, 5000, [car(1, 1, 1)], { raceTime: 5 })]), []);
    assert.deepEqual(run([...before, ...over(250, 5000, [car(1, 1, 1)], { state: "finishing" })]), []);
});

test("practice and qualifying tell no places and no stops", () => {
    const q = { stageName: "Q1", kind: "qualifying" };
    assert.deepEqual(run([[0, [car(1, 1, 9)], q], ...over(250, 5000, [car(1, 1, 1, { inPit: true })], q)]), []);
});

function game(options = {}) {
    const clock = { now: 1000 };
    const page = { controls: "ControlPanel_container", other: false };
    const document = { querySelector: (q) => q === ".ControlPanel_container" ? (page.controls === null ? null : { className: page.controls }) : page.other || q === page.up ? {} : null };
    const { m, used } = lane(document, clock);
    class Row {
        constructor(teamID, carID) {
            this.state = { teamID, hover: false };
            this.props = { standing: { carID, driverID: carID + 100 }, selectedDriverID: 0 };
            this.redraws = 0;
        }
        draw() { return this.render(this.props, this.state); }
        render() { return h("div", { className: "RaceStandingsRow_root" }, h("div", { className: "RaceStandingsRow_name" }, "COD")); }
        componentWillUnmount() { this.gone = true; }
        enqueueForceUpdate() { this.redraws += 1; }
        forceUpdate() { this.redraws += 1; }
    }
    const stock = { render: Row.prototype.render, unmount: Row.prototype.componentWillUnmount };
    let state = options.state || room({ showing: { shows: true } });
    let watchers = [];
    const store = {
        get: () => state,
        watch: (sel, fn, o) => {
            const w = { fn, pick: typeof sel === "function" ? sel : (s) => s[sel] };
            watchers.push(w);
            if (o && o.now)
                fn(w.pick(state));
            return () => { watchers = watchers.filter((x) => x !== w); };
        },
    };
    let poll = null;
    let line = null;
    let sheets = [];
    const errors = [];
    const std = {
        h, preact: { Component: class { constructor(p) { this.props = p; } } },
        screen: { view: options.view || "RaceWeekend", is: () => page.screen !== false },
        race: { session: session(), cars: [car(1, 1, 3), car(2, 4, 8)] },
        log: { error: (e) => errors.push(e), warn: (e) => errors.push(e) },
        events: { on: (_n, fn) => { poll = fn; return { remove: () => { poll = null; } }; } },
        ui: { mount: (area, C, props) => { line = new C(props); line.area = area; return { update: (p) => { Object.assign(line.props, p); }, remove: () => { line = null; } }; } },
        game: {
            require: (id) => Promise.resolve(options.noRow ? null : id.endsWith("RaceStandingsRow") ? { RaceStandingsRow: Row } : null),
            cssText: (text) => { const s = { text, remove: () => { sheets = sheets.filter((x) => x !== s); } }; sheets.push(s); return s; },
        },
    };
    return {
        m, std, store, page, clock, used, Row, stock, errors,
        poll: () => poll && poll(), line: () => line, polls: () => poll, watchers: () => watchers, sheets: () => sheets,
        set: (next) => { state = next; watchers.slice().forEach((w) => w.fn(w.pick(state))); },
    };
}

test("the tower gets a line on another player's car and nothing over the game's own text", async () => {
    const g = game();
    const off = g.m.mount(g.std, g.store, {});
    await new Promise(setImmediate);
    const rival = new g.Row(1, 1);
    const own = new g.Row(4, 2);
    const other = new g.Row(7, 9);
    rival.state.hover = true;
    g.poll();
    assert.equal(find(rival.draw(), "mp-live-edge").props.style.backgroundColor, "var(--team1)");
    assert.equal(words(rival.draw()), "COD", "no words of ours in the row");
    assert.equal(own.draw().children.length, 1, "the game already marks your own cars");
    assert.equal(other.draw().children.length, 1);
    off();
    assert.equal(g.Row.prototype.render, g.stock.render);
    assert.equal(g.Row.prototype.componentWillUnmount, g.stock.unmount);
    assert.ok(rival.redraws > 0, "the rows are drawn again without us");
});

test("pointing at a car or moving the camera to it names its player in the line", async () => {
    const g = game();
    g.m.mount(g.std, g.store, {});
    await new Promise(setImmediate);
    g.poll();
    g.clock.now += 9000;
    const said = () => { g.poll(); return words(g.line().render()); };
    const usual = "Shared race You see the host's race live";
    const rival = new g.Row(1, 1);
    const own = new g.Row(4, 2);
    assert.equal(said(), usual);
    rival.state.hover = true;
    rival.draw();
    assert.equal(said(), "Anna manages C1");
    rival.state.hover = false;
    rival.draw();
    assert.equal(said(), usual);
    own.state.hover = true;
    own.draw();
    assert.equal(said(), usual, "you know your own cars");
    own.state.hover = false;
    own.props.selectedDriverID = 102;
    own.draw();
    rival.props.selectedDriverID = 101;
    rival.draw();
    assert.equal(said(), "Anna manages C1");
    g.clock.now += 3000;
    rival.draw();
    assert.equal(said(), usual, "the camera stays, the name goes");
});

test("an error of ours leaves the game's row as it is, and ends the marks after three", async () => {
    const g = game();
    g.m.mount(g.std, g.store, {});
    await new Promise(setImmediate);
    const broken = new g.Row(1, 1);
    broken.props.standing = null;
    assert.equal(words(broken.draw()), "COD");
    assert.equal(new g.Row(1, 1).draw().children.length, 2, "the other rows keep theirs");
    broken.draw();
    broken.draw();
    assert.equal(new g.Row(1, 1).draw().children.length, 1);
    assert.equal(g.errors.length, 1);
});

test("the line follows the game's screen: hidden with its controls, in the other views and during a radio question", () => {
    const g = game();
    const off = g.m.mount(g.std, g.store, {});
    g.poll();
    assert.equal(g.line().area, "weekend.bottom");
    assert.match(words(g.line().render()), /^Shared race You and Anna race\. Cleo watches$/);
    g.clock.now += 9000;
    g.poll();
    assert.equal(words(g.line().render()), "Shared race You see the host's race live", "the names go after a while");
    for (const c of ["ControlPanel_container hideUI", "ControlPanel_container comms Negative dilemma", null]) {
        g.page.controls = c;
        g.poll();
        assert.equal(g.line().render(), null, String(c));
    }
    g.page.controls = "ControlPanel_container";
    g.page.other = true;
    g.poll();
    assert.equal(g.line().render(), null);
    g.page.other = false;
    g.std.race.session = session({ paused: true });
    g.poll();
    assert.ok(find(g.line().render(), "mp-live-line-raised"), "above the game's Hide UI prompt");
    g.line().componentWillUnmount();
    assert.ok(!g.used.moves.includes("stop all"), "never stops another module's animations");
    off();
    assert.equal(g.line(), null);
    assert.equal(g.polls(), null);
    assert.equal(g.watchers().length, 0);
    assert.equal(g.used.kit, 0);
});

test("the line is away while the host's panel for a race at its lights is up", () => {
    const g = game();
    g.m.mount(g.std, g.store, {});
    g.poll();
    assert.match(words(g.line().render()), /^Shared race/);
    g.page.up = ".f1m-startwait";
    g.poll();
    assert.equal(g.line().render(), null);
    g.page.up = null;
    g.poll();
    assert.match(words(g.line().render()), /^Shared race/);
});

test("a moment takes the line's place and marks its row", async () => {
    const g = game();
    g.m.mount(g.std, g.store, {});
    await new Promise(setImmediate);
    const rival = new g.Row(1, 1);
    rival.draw();
    g.poll();
    g.clock.now += 250;
    g.std.race.cars = [car(1, 1, 3, { inPit: true }), car(2, 4, 8)];
    const before = rival.redraws;
    g.poll();
    assert.equal(words(g.line().render()), "Anna C1 pits from P3");
    assert.equal(rival.redraws, before + 1);
    assert.ok(find(rival.draw(), "mp-live-edge-now"));
});

test("leaving the race state takes the line away, and only the race weekend and the map get anything", () => {
    const g = game();
    g.m.mount(g.std, g.store, {});
    g.poll();
    g.set(room({}, { race: null }));
    g.poll();
    assert.equal(g.line().render(), null);
    const hub = game({ view: "TeamManagement" });
    hub.m.mount(hub.std, hub.store, {})();
    assert.equal(hub.watchers().length, 0);
    assert.equal(hub.line(), null);
});

test("the map gives players' dots a thicker ring, never a larger dot, and takes that back", () => {
    const g = game({ view: "MinimapContent" });
    const off = g.m.mount(g.std, g.store, {});
    assert.equal(g.sheets().length, 1);
    assert.match(g.sheets()[0].text, /\.small\.team1 \{[^]*\.small\.team4 \{/);
    assert.doesNotMatch(g.sheets()[0].text, /(^|[{;\s])(width|height): /);
    g.set({ room: null, live: null });
    assert.equal(g.sheets().length, 0);
    off();
});

test("an update with 20 cars and 20 redrawn rows stays below 1 ms", async () => {
    const g = game();
    g.m.mount(g.std, g.store, {});
    await new Promise(setImmediate);
    const rows = Array.from({ length: 20 }, (_, i) => new g.Row(1 + (i >> 1), i));
    const samples = [];
    for (let n = 0; n < 2000; n++) {
        g.clock.now += 250;
        g.std.race.cars = rows.map((_, i) => car(i, 1 + (i >> 1), 1 + (i + n) % 20));
        const t = process.hrtime.bigint();
        g.poll();
        rows.forEach((r) => r.draw());
        samples.push(Number(process.hrtime.bigint() - t) / 1e6);
    }
    samples.sort((a, b) => a - b);
    assert.ok(samples[1000] < 1, "median " + samples[1000] + " ms");
});

test("the styles use what Gameface can draw and the room's style rules", () => {
    assert.doesNotMatch(css, /var\([^)]*,/, "no var() with a fallback");
    assert.doesNotMatch(css, /display:\s*grid|box-shadow|infinite/);
    for (const [, body] of css.matchAll(/@keyframes [^{]+\{((?:[^{}]*\{[^}]*\})*)/g))
        assert.doesNotMatch(body, /\b(left|top|width|height|margin)\b/);
    for (const [, size] of css.matchAll(/font-size: ([\d.]+)vh/g))
        assert.ok(Number(size) >= 1.6, size + "vh");
});

test("names in Cyrillic and Japanese go through kit, which loads their fonts, and every font has them behind it", async () => {
    const g = game({ state: { room: { code: "x" }, live: { me: "b", members: [{ ...ANNA, name: "Анна" }, BEN, { ...CLEO, name: "さくら" }], race: { session: "Race", rate: 4, rate_by: { member: "a" } } } } });
    g.m.mount(g.std, g.store, {});
    await new Promise(setImmediate);
    g.poll();
    g.line().render();
    assert.ok(g.used.read.includes("You and Анна race. さくら watches"));
    const rival = new g.Row(1, 1);
    rival.state.hover = true;
    rival.draw();
    g.poll();
    g.line().render();
    assert.ok(g.used.read.includes("Анна"));
    const fonts = [...css.matchAll(/font-family: ([^;]+);/g)].map((m) => m[1]);
    assert.ok(fonts.length > 0);
    for (const f of fonts)
        assert.match(f, /^(F1|Display|Paragraph)Font, Mp\1Ru, Mp\1Jp$/);
});
