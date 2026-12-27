import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const source = fs.readFileSync(path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer/main.js"), "utf8");

function addon() {
    let factory = null;
    vm.runInNewContext(source, { define: (_deps, f) => { factory = f; }, Promise, setTimeout, clearTimeout });
    return factory();
}

const { createLaunch, sayCalm, seasonsApi, underDialog } = addon();
const plain = (x) => JSON.parse(JSON.stringify(x));

function rig(intent, over = {}) {
    const calls = { fetch: 0, posts: [], careers: [], loads: [] };
    const state = { menu: true, hub: true, intent };
    const deps = {
        atMenu: () => state.menu,
        wait: () => Promise.resolve(),
        fetch: () => {
            calls.fetch += 1;
            return state.intent instanceof Error ? Promise.reject(state.intent) : Promise.resolve(state.intent);
        },
        post: (p, body) => { calls.posts.push([p, body]); return Promise.resolve({ ok: true }); },
        api: () => ({
            newCareer: (i) => { calls.careers.push(i); return Promise.resolve({ slot: "save8" }); },
            load: (slot) => { calls.loads.push(slot); return Promise.resolve(); },
        }),
        waitHub: () => Promise.resolve(state.hub),
        log: () => {},
        ...over,
    };
    return { launch: createLaunch(deps), calls, state };
}

const create = {
    action: "create", team: 3, manager: { first: "Ada", last: "Lovelace" },
    settings: { first_time_guidance: false, race_sim_ai_difficulty: 2, car_dev_difficulty: 1 },
};

test("none does nothing and is asked once", async () => {
    const { launch, calls } = rig({ action: "none" });
    assert.equal(await launch.run(), "none");
    assert.equal(await launch.run(), "skipped");
    assert.equal(calls.fetch, 1);
    assert.deepEqual(plain(calls.posts), []);
});

test("load loads the given slot once and reports it", async () => {
    const { launch, calls } = rig({ action: "load", slot: "save7" });
    assert.equal(await launch.run(), "loaded");
    assert.equal(await launch.run(), "skipped");
    assert.deepEqual(calls.loads, ["save7"]);
    assert.deepEqual(calls.careers, []);
    assert.deepEqual(plain(calls.posts), [["/room/loaded", { slot: "save7" }]]);
});

test("create runs the new career with no picker and reports the new slot", async () => {
    const { launch, calls } = rig(create);
    assert.equal(await launch.run(), "created");
    assert.equal(calls.careers.length, 1);
    assert.equal(calls.careers[0].team, 3);
    assert.deepEqual(calls.loads, []);
    assert.deepEqual(plain(calls.posts), [["/room/created", { slot: "save8" }]]);
});

test("nothing happens off the main menu, and it waits for it", async () => {
    const { launch, calls, state } = rig({ action: "load", slot: "save7" });
    state.menu = false;
    assert.equal(await launch.run(), "skipped");
    assert.equal(calls.fetch, 0);
    state.menu = true;
    assert.equal(await launch.run(), "loaded");
});

test("two runs at once act once", async () => {
    const { launch, calls } = rig({ action: "load", slot: "save7" });
    const both = await Promise.all([launch.run(), launch.run()]);
    assert.deepEqual(both.sort(), ["loaded", "skipped"]);
    assert.equal(calls.loads.length, 1);
});

test("a bridge that does not answer is not acted on and can be asked again", async () => {
    const { launch, calls, state } = rig(new Error("down"));
    assert.equal(await launch.run(), "unanswered");
    assert.deepEqual(plain(calls.posts), []);
    state.intent = { action: "load", slot: "save7" };
    assert.equal(await launch.run(), "loaded");
});

test("a bridge that never answers stops being asked", async () => {
    const { launch, calls } = rig(new Error("down"));
    for (let i = 0; i < 8; i++) await launch.run();
    assert.equal(calls.fetch, 5);
    assert.equal(launch.started(), true);
});

test("a failed load posts failed with the step", async () => {
    const { launch, calls } = rig({ action: "load", slot: "save7" }, {
        api: () => ({ load: () => Promise.reject(new Error("boom")), newCareer: () => Promise.reject(new Error("x")) }),
    });
    assert.equal(await launch.run(), "failed");
    assert.deepEqual(plain(calls.posts), [["/room/failed", { step: "load", why: "boom" }]]);
});

test("a career that never opens posts failed, not loaded", async () => {
    const { launch, calls, state } = rig({ action: "load", slot: "save7" });
    state.hub = false;
    assert.equal(await launch.run(), "failed");
    assert.equal(calls.posts[0][0], "/room/failed");
    assert.equal(calls.posts[0][1].step, "load");
});

test("a new career whose slot the game did not name is reported with a null slot for the launcher to find", async () => {
    const { launch, calls } = rig(create, {
        api: () => ({ newCareer: () => Promise.resolve({ slot: null }), load: () => Promise.resolve() }),
    });
    assert.equal(await launch.run(), "created");
    assert.deepEqual(plain(calls.posts), [["/room/created", { slot: null }]]);
});

test("a slot name the launcher can't use fails at save", async () => {
    const { launch, calls } = rig(create, {
        api: () => ({ newCareer: () => Promise.resolve({ slot: "../x" }), load: () => Promise.resolve() }),
    });
    assert.equal(await launch.run(), "failed");
    assert.equal(calls.posts[0][1].step, "save");
});

test("a bad slot name or team is refused before the game is touched", async () => {
    let r = rig({ action: "load", slot: "../autosave" });
    assert.equal(await r.launch.run(), "failed");
    assert.deepEqual(r.calls.loads, []);
    r = rig({ ...create, team: 0 });
    assert.equal(await r.launch.run(), "failed");
    assert.deepEqual(r.calls.careers, []);
});

test("a game build without the seasons API fails at api and stays at the menu", async () => {
    const { launch, calls } = rig({ action: "load", slot: "save7" }, { api: () => null });
    assert.equal(await launch.run(), "failed");
    assert.equal(calls.posts[0][1].step, "api");
    assert.equal(seasonsApi({ career: {} }), null);
    assert.equal(seasonsApi({ career: { newCareer() {}, load() {} } }), null);
    assert.equal(seasonsApi({}), null);
});

test("a failing report is itself reported as failed", async () => {
    const posts = [];
    const { launch } = rig({ action: "load", slot: "save7" }, {
        post: (p, b) => { posts.push([p, b.step ?? null]); return p === "/room/loaded" ? Promise.reject(new Error("409")) : Promise.resolve({}); },
    });
    assert.equal(await launch.run(), "failed");
    assert.deepEqual(plain(posts), [["/room/loaded", null], ["/room/failed", "report"]]);
});

test("the seasons adapter maps the launcher's settings onto std.career.newCareer", async () => {
    let seen = null;
    const api = seasonsApi({ career: { newCareer: (o) => { seen = o; return Promise.resolve({ slot: "save1" }); }, loadGame: () => Promise.resolve() } });
    await api.newCareer(create);
    assert.deepEqual(plain(seen), {
        team: 3, show: false,
        settings: { firstName: "Ada", lastName: "Lovelace", guidance: false, raceAI: "medium", carDevelopment: "easy" },
    });
});

test("the adapter maps every difficulty number to the game's names and leaves others unset", async () => {
    const seen = [];
    const api = seasonsApi({ career: { newCareer: (o) => { seen.push(o.settings); return Promise.resolve({ slot: "s" }); }, loadGame: () => Promise.resolve() } });
    for (const n of [0, 1, 2, 3, 4, 9]) {
        await api.newCareer({ ...create, settings: { ...create.settings, race_sim_ai_difficulty: n, car_dev_difficulty: 4 - (n % 5) } });
    }
    assert.deepEqual(seen.map((x) => x.raceAI ?? null), ["veryEasy", "easy", "medium", "hard", "veryHard", null]);
    assert.deepEqual(seen.map((x) => x.carDevelopment ?? null), ["veryHard", "hard", "medium", "easy", "veryEasy", "veryEasy"]);
});

test("only the native std.career.load present reports failed at api and never calls it", async () => {
    let nativeCalls = 0;
    const std = { career: { newCareer: () => Promise.resolve({ slot: "s" }), load: () => { nativeCalls += 1; return Promise.resolve(); } } };
    const { launch, calls } = rig({ action: "load", slot: "save7" }, { api: () => seasonsApi(std) });
    assert.equal(await launch.run(), "failed");
    assert.equal(calls.posts[0][1].step, "api");
    assert.equal(nativeCalls, 0);
});

test("the adapter loads through std.career.loadGame with no overlay", async () => {
    let seen = null;
    const api = seasonsApi({ career: { newCareer: () => Promise.resolve({}), load: () => { throw new Error("native"); }, loadGame: (slot, o) => { seen = [slot, o]; return Promise.resolve(); } } });
    await api.load("save7");
    assert.deepEqual(plain(seen), ["save7", { show: false }]);
});

test("a new career the game takes off the main menu is left for the hub to report", async () => {
    const { launch, calls, state } = rig(create, {
        api: () => ({ newCareer: () => { state.menu = false; return Promise.reject(new Error("view gone")); }, load: () => Promise.resolve() }),
    });
    assert.equal(await launch.run(), "handed");
    assert.deepEqual(plain(calls.posts), []);
});

test("at the hub a pending new career is reported with the slot the std saved it in", async () => {
    const lines = [];
    const { launch, calls, state } = rig(create, {
        api: () => ({ newCareer: () => Promise.reject(new Error("no")), load: () => Promise.resolve(), created: () => Promise.resolve({ slot: "save9" }) }),
        trace: (l) => lines.push(l),
    });
    state.menu = false;
    assert.equal(await launch.resume(), "created");
    assert.equal(await launch.resume(), "skipped");
    assert.equal(calls.fetch, 1);
    assert.deepEqual(plain(calls.posts), [["/room/created", { slot: "save9" }]]);
    assert.ok(lines.some((l) => l.startsWith("hub: launcher asks create")));
});

test("at the hub a std that can't finish a new career fails at save", async () => {
    const { launch, calls, state } = rig(create);
    state.menu = false;
    assert.equal(await launch.resume(), "failed");
    assert.equal(calls.posts[0][0], "/room/failed");
    assert.equal(calls.posts[0][1].step, "save");
});

test("at the hub a pending load is reported, and nothing is asked at the menu", async () => {
    const { launch, calls, state } = rig({ action: "load", slot: "save7" });
    assert.equal(await launch.resume(), "skipped");
    assert.equal(calls.fetch, 0);
    state.menu = false;
    assert.equal(await launch.resume(), "loaded");
    assert.deepEqual(plain(calls.posts), [["/room/loaded", { slot: "save7" }]]);
});

test("at the hub with nothing asked nothing is posted", async () => {
    const { launch, calls, state } = rig({ action: "none" });
    state.menu = false;
    assert.equal(await launch.resume(), "none");
    assert.deepEqual(plain(calls.posts), []);
});

test("the adapter passes the std's created promise through when it has one", async () => {
    const api = seasonsApi({ career: { newCareer() {}, loadGame() {}, created: () => Promise.resolve({ slot: "save4" }) } });
    assert.deepEqual(plain(await api.created()), { slot: "save4" });
    assert.equal(seasonsApi({ career: { newCareer() {}, loadGame() {} } }).created, null);
});

const season = { ...create, career: "swofty.f1m-seasons-2021/2021" };

test("the adapter hands the career type to the std's newCareer", async () => {
    const seen = [];
    const api = seasonsApi({ career: { newCareer: (o) => { seen.push(o); return Promise.resolve({}); }, loadGame() {}, seasonFlow: () => Promise.resolve({ state: "none" }) } });
    await api.newCareer(season);
    await api.newCareer(create);
    assert.equal(seen[0].type, "swofty.f1m-seasons-2021/2021");
    assert.equal(seen[1].type, undefined);
    assert.equal(typeof api.seasonFlow, "function");
    assert.equal(seasonsApi({ career: { newCareer() {}, loadGame() {} } }).seasonFlow, null);
});

test("a season create hands the type to the std and reports nothing at the menu", async () => {
    const careers = [];
    const { launch, calls } = rig(season, {
        api: () => ({
            newCareer: (i) => { careers.push(i); return new Promise(() => {}); },
            seasonFlow: () => Promise.resolve({ state: "none" }),
            load: () => Promise.resolve(),
        }),
    });
    const ran = launch.run();
    await new Promise((r) => setTimeout(r, 20));
    assert.equal(careers.length, 1);
    assert.equal(careers[0].career, "swofty.f1m-seasons-2021/2021");
    assert.deepEqual(plain(calls.posts), []);
    void ran;
});

test("at the main menu after the season restart a running flow is left to the std, not created again", async () => {
    const { launch, calls } = rig(season, {
        api: () => ({
            newCareer: () => { throw new Error("must not run again"); },
            seasonFlow: () => Promise.resolve({ state: "running", stage: "born-start" }),
            load: () => Promise.resolve(),
        }),
    });
    assert.equal(await launch.run(), "resuming");
    assert.deepEqual(plain(calls.posts), []);
});

test("a season flow that failed is reported as failed at season", async () => {
    const { launch, calls } = rig(season, {
        api: () => ({
            newCareer: () => { throw new Error("must not run again"); },
            seasonFlow: () => Promise.resolve({ state: "failed", why: "no hub" }),
            load: () => Promise.resolve(),
        }),
    });
    assert.equal(await launch.run(), "failed");
    assert.deepEqual(plain(calls.posts), [["/room/failed", { step: "season", why: "no hub" }]]);
});

test("a season flow that fails while the menu is open is reported as failed at season", async () => {
    let end = null;
    const { launch, calls } = rig(season, {
        api: () => ({
            newCareer: () => { throw new Error("must not run again"); },
            seasonFlow: () => Promise.resolve({ state: "running", stage: "born-start", ended: new Promise((r) => { end = r; }) }),
            load: () => Promise.resolve(),
        }),
    });
    assert.equal(await launch.run(), "resuming");
    assert.deepEqual(plain(calls.posts), []);
    end({ state: "failed", why: "no build" });
    await new Promise((r) => setTimeout(r, 0));
    assert.deepEqual(plain(calls.posts), [["/room/failed", { step: "season", why: "no build" }]]);
});

test("at the hub a career that opened without its season fails at season, not at save", async () => {
    const { launch, calls, state } = rig(season, {
        api: () => ({ created: () => Promise.reject(Object.assign(new Error("it opened without its 2014 season"), { step: "season" })) }),
    });
    state.menu = false;
    assert.equal(await launch.resume(), "failed");
    assert.deepEqual(plain(calls.posts), [["/room/failed", { step: "season", why: "it opened without its 2014 season" }]]);
});

test("a season create on a std that can't make seasons fails at create", async () => {
    const { launch, calls } = rig(season, { api: () => ({ newCareer: () => Promise.resolve({}), load: () => Promise.resolve() }) });
    assert.equal(await launch.run(), "failed");
    assert.equal(calls.posts[0][1].step, "create");
});

test("at the first hub a season career that is saved but not yet seasoned reports nothing", async () => {
    const { launch, calls, state } = rig(season, {
        api: () => ({ created: () => Promise.resolve({ slot: "save9", career: season.career, seasoned: false }) }),
    });
    state.menu = false;
    assert.equal(await launch.resume(), "handed");
    assert.deepEqual(plain(calls.posts), []);
});

test("at the hub after the season load the season-applied slot is reported", async () => {
    const { launch, calls, state } = rig(season, {
        api: () => ({ created: () => Promise.resolve({ slot: "save9", career: season.career, seasoned: true }) }),
    });
    state.menu = false;
    assert.equal(await launch.resume(), "created");
    assert.deepEqual(plain(calls.posts), [["/room/created", { slot: "save9" }]]);
});

test("a hub whose career is not the asked season fails at season", async () => {
    const { launch, calls, state } = rig(season, {
        api: () => ({ created: () => Promise.resolve({ slot: "save9", career: "stock", seasoned: true }) }),
    });
    state.menu = false;
    assert.equal(await launch.resume(), "failed");
    assert.equal(calls.posts[0][1].step, "season");
});

test("the menu's button loads the room's save again after a failure, and never beside a running start", async () => {
    const { launch, calls, state } = rig({ action: "load", slot: "save7" });
    state.hub = false;
    const first = launch.run();
    assert.equal(plain(await launch.open("save7")).ok, false, "the start is still running");
    assert.equal(await first, "failed");
    assert.deepEqual(plain(launch.info()), { state: "failed", action: "load", slot: "save7", step: "load", why: "the career did not open" });
    state.hub = true;
    assert.deepEqual(plain(await launch.open(null)), { ok: true, reason: null });
    assert.deepEqual(calls.loads, ["save7", "save7"]);
    assert.equal(launch.info().state, "loaded");
});

test("the menu's button refuses a bad save name and any place but the main menu", async () => {
    const { launch, calls, state } = rig({ action: "none" });
    await launch.run();
    assert.equal((await launch.open("../save")).ok, false);
    assert.equal((await launch.open(null)).ok, false);
    state.menu = false;
    assert.equal((await launch.open("save7")).ok, false);
    assert.deepEqual(calls.loads, []);
});

test("the launch state follows a start and tells who listens", async () => {
    const seen = [];
    const { launch } = rig({ action: "load", slot: "save7" }, { changed: (i) => seen.push(i.state) });
    assert.equal(launch.info().state, "pending");
    await launch.run();
    assert.deepEqual(seen, ["opening", "loaded"]);
});

// The page's own wiring, with the launcher and the game's screens played.
async function wired(view, screen, { down = 0, engine = null, loadGame = null, data = undefined } = {}) {
    const posts = [], loads = [], heard = [], lines = [], timers = new Map();
    const bridge = { down, asked: 0 };
    let factory = null, serial = 0;
    class XMLHttpRequest {
        open(method, url) { this.method = method; this.path = url.replace("http://launcher", ""); }
        send(body) {
            if (this.path === "/room/launch")
                bridge.asked += 1;
            if (this.path === "/room/launch" ? bridge.asked <= bridge.down : bridge.silent) {
                Promise.resolve().then(() => this.onerror());
                return;
            }
            if (this.path === "/room/trace")
                lines.push(JSON.parse(body).line);
            if (this.method === "POST" && this.path !== "/room/trace")
                posts.push([this.path, JSON.parse(body)]);
            this.status = 200;
            this.responseText = JSON.stringify(this.path === "/room/launch" ? { action: "load", slot: "save7" } : { ok: true });
            Promise.resolve().then(() => this.onload());
        }
    }
    vm.runInNewContext(source, {
        define: (_deps, f) => { factory = f; }, Promise, XMLHttpRequest,
        setTimeout: (fn, ms) => { timers.set(++serial, { fn, ms }); return serial; }, clearTimeout: (id) => timers.delete(id),
    });
    const settle = async () => { for (let i = 0; i < 60; i++) await Promise.resolve(); };
    const at = { view, current: screen, is: (id) => at.current === id };
    const launch = factory().wire({
        options: { bridge: "http://launcher" }, screen: at, log: { info() {}, error(e) { throw new Error(e); } },
        events: { on: (_n, fn) => { heard.push(fn); return { remove() { heard.splice(heard.indexOf(fn), 1); } }; } },
        game: { require: () => Promise.resolve(engine), data },
        career: { newCareer: () => Promise.resolve({}), loadGame: (slot, o) => { loads.push(slot); return loadGame ? loadGame(o) : Promise.resolve(); } },
    });
    await settle();
    return {
        posts, loads, lines, bridge, launch,
        async go(id, weekend = null) { at.current = id; heard.slice().forEach((fn) => fn({ id, view, weekend })); await settle(); },
        async pass(ms) { const due = [...timers].filter(([, t]) => t.ms <= ms); due.forEach(([id, t]) => { timers.delete(id); t.fn(); }); await settle(); },
    };
}

test("the career's empty home over the main menu is no opened career, and the save is still loaded", async () => {
    const w = await wired("Frontend", "mainmenu");
    await w.go("hub");
    assert.deepEqual(plain(w.posts), []);
    await w.go("mainmenu");
    await w.pass(1500);
    assert.equal(w.loads.length, 1);
    await w.go("hub");
    assert.deepEqual(plain(w.posts), [], "a home on the menu's page does not end the wait for the career");
});

test("a page that comes up with the empty home on it reports nothing either", async () => {
    const w = await wired("Frontend", "hub");
    assert.deepEqual(plain(w.posts), []);
});

test("the career's own page reports the load, whether its home is up already or comes later", async () => {
    assert.deepEqual(plain((await wired("TeamManagement", "hub")).posts), [["/room/loaded", { slot: "save7" }]]);
    const late = await wired("TeamManagement", "other");
    assert.deepEqual(plain(late.posts), []);
    await late.go("hub");
    assert.deepEqual(plain(late.posts), [["/room/loaded", { slot: "save7" }]]);
});

const anEngine = () => ({ sent: [], sendEvent(...a) { this.sent.push(a); } });

test("a launcher that didn't answer is asked again with growing gaps, and the save is loaded once", async () => {
    const w = await wired("Frontend", "mainmenu", { down: 2, engine: anEngine() });
    await w.pass(1500);
    assert.equal(w.bridge.asked, 1);
    await w.pass(2999);
    assert.equal(w.bridge.asked, 1, "not before the first gap is over");
    await w.pass(3000);
    await w.pass(1500);
    assert.equal(w.bridge.asked, 2);
    await w.pass(3000);
    assert.equal(w.bridge.asked, 2, "the second gap is longer");
    await w.pass(6000);
    await w.pass(1500);
    assert.deepEqual(w.loads, ["save7"]);
    for (const ms of [12000, 24000, 1500]) await w.pass(ms);
    assert.equal(w.bridge.asked, 3);
    assert.deepEqual(w.loads, ["save7"], "nothing is loaded twice");
    assert.ok(w.lines.some((l) => l.startsWith("launcher not asked, try 1 of 5: ")), w.lines.join());
});

test("the launcher is not asked for ever", async () => {
    const w = await wired("Frontend", "mainmenu", { down: 99, engine: anEngine() });
    for (let i = 0; i < 12; i++) { await w.pass(24000); }
    assert.equal(w.bridge.asked, 5);
    assert.deepEqual(w.loads, []);
});

test("a save the player opened meanwhile is not loaded over, whether before the launcher is asked again or while it answers", async () => {
    for (const early of [true, false]) {
        const engine = anEngine();
        const w = await wired("Frontend", "mainmenu", { down: 1, engine });
        await w.pass(1500);
        if (early)
            engine.sendEvent("LoadGame", "save3");
        await w.pass(3000);
        engine.sendEvent("ContinueGame");
        await w.pass(1500);
        assert.deepEqual(w.loads, []);
        assert.equal(w.bridge.asked, early ? 1 : 2);
        assert.equal(engine.sent.length, early ? 2 : 1, "the game still hears its own events");
    }
});

test("a press the game didn't act on leaves the room's button free, and that loads the save once", async () => {
    const engine = anEngine();
    const w = await wired("Frontend", "mainmenu", { engine });
    engine.sendEvent("ContinueGame");
    await w.pass(1500);
    assert.deepEqual(w.loads, []);
    assert.equal(w.launch.info().state, "none");
    assert.ok(w.lines.some((l) => l.startsWith("load: something opened a career first")), w.lines.join());
    w.launch.open("save7");
    for (let i = 0; i < 60; i++) await Promise.resolve();
    assert.deepEqual(w.loads, ["save7"]);
});

test("without a way to see what the player opens the launcher is not asked again by itself", async () => {
    const w = await wired("Frontend", "mainmenu", { down: 1 });
    for (let i = 0; i < 6; i++) await w.pass(24000);
    assert.equal(w.bridge.asked, 1);
});

test("a load the game never gets ready for ends with a reason and is not sent afterwards", async () => {
    let wanted = null;
    const w = await wired("Frontend", "mainmenu", { engine: anEngine(), loadGame: (o) => { wanted = o.wanted; return new Promise(() => {}); } });
    await w.pass(1500);
    assert.equal(wanted(), true);
    await w.pass(29999);
    assert.deepEqual(plain(w.posts), []);
    await w.pass(30000);
    assert.equal(wanted(), false, "one that gets ready late is given up");
    assert.equal(w.posts[0][0], "/room/failed");
    assert.equal(w.posts[0][1].step, "prepare");
    assert.match(w.posts[0][1].why, /didn't get ready to open the save/);
});

test("a load that was sent and changed nothing is written down once, and is not sent again", async () => {
    const w = await wired("Frontend", "mainmenu", { engine: anEngine() });
    await w.pass(1500);
    await w.pass(30000);
    const said = w.lines.filter((l) => l.startsWith("load: save7 was sent, and the game is still at its main menu"));
    assert.equal(said.length, 1);
    assert.deepEqual(w.loads, ["save7"]);
});

// The game's side of a load: busy with its saves until `freeAt`, it throws the first `lost` loads away. One it takes makes
// it busy for `reads` and brings up the career's home `opensAfter` later. `seen`: whether looks catch that work, else only
// the listener does.
function saves({ freeAt = 0, lost = 0, reads = 300, opensAfter = 2000, readable = true, seen = true, stall = null, over = {} } = {}) {
    const g = { now: 0, sent: [], lines: [], taken: null, begun: 0, menu: true, opens: 0, listeners: new Set() };
    const reading = () => g.taken !== null && g.now < g.taken + reads;
    const busy = () => g.now < freeAt || reading();
    let due = [], home = [], ticking = false;
    const tick = () => {
        g.now += stall && g.now >= stall && !g.stalled ? (g.stalled = 5000) : 10;
        if (g.at)
            g.at(g);
        if (g.taken !== null && g.now >= g.taken + opensAfter && g.menu) {
            g.menu = false;
            home.splice(0).forEach((f) => f(true));
        }
        const ready = due.filter((d) => d.until <= g.now);
        due = due.filter((d) => d.until > g.now);
        ready.forEach((d) => d.done());
        ticking = due.length > 0;
        if (ticking)
            setImmediate(tick);
    };
    const after = (ms, done) => {
        due.push({ until: g.now + ms, done });
        if (!ticking) {
            ticking = true;
            setImmediate(tick);
        }
    };
    const r = rig({ action: "load", slot: "save7" }, {
        atMenu: () => g.menu,
        wait: (ms) => new Promise((done) => after(ms, done)),
        clock: () => g.now,
        saveBusy: () => (readable ? g.now < freeAt || (seen && reading()) : null),
        onSaveBusy: (f) => { g.listeners.add(f); return { remove: () => g.listeners.delete(f) }; },
        opens: () => g.opens,
        watched: () => true,
        trace: (l) => g.lines.push(l),
        waitHub: (ms) => new Promise((done) => { home.push(done); after(ms, () => done(false)); }),
        api: () => ({ load: async (_slot, wanted) => {
            if (g.onPrepare)
                await g.onPrepare(g, after);
            if (!wanted())
                throw new Error("given up");
            g.sent.push(g.now);
            g.opens += 1;
            if (g.taken !== null && g.menu)
                g.twice = true;
            if (!busy() && g.sent.length > lost && g.taken === null) {
                g.taken = g.now;
                g.begun += 1;
                [...g.listeners].forEach((f) => f());
            }
        } }),
        ...over,
    });
    return Object.assign(g, { launch: r.launch, posts: r.calls.posts });
}

test("a load waits while the game is busy with its saves, and is then sent once", async () => {
    const g = saves({ freeAt: 7000 });
    assert.equal(await g.launch.run(), "loaded");
    assert.equal(g.sent.length, 1);
    assert.ok(g.sent[0] >= 7000, String(g.sent));
    assert.equal(g.lines.filter((l) => l === "save handler busy, waiting").length, 1);
    assert.ok(g.lines.includes("save handler free after 6 s"), g.lines.join());
    assert.ok(g.lines.includes("load sent (1)"));
});

test("a game that stays busy for ever gets no load, and the start ends with a reason and a free button", async () => {
    const g = saves({ freeAt: Infinity });
    assert.equal(await g.launch.run(), "failed");
    assert.deepEqual(g.sent, []);
    assert.ok(g.now >= 120000 && g.now < 125000, String(g.now));
    assert.ok(g.lines.includes("save handler still busy after 120 s, save7 is not sent"), g.lines.join());
    assert.equal(g.posts[0][0], "/room/failed");
    assert.match(g.posts[0][1].why, /still busy with its saves/);
    assert.match((await g.launch.open("save7")).reason, /still busy with its saves/, "the button tries again and isn't blocked");
});

test("a game that gets busy while the load is prepared gets it afterwards, and that counts as one", async () => {
    let until = 0;
    const g = saves({ over: { saveBusy: () => g.now < until || (g.taken !== null && g.now < g.taken + 300) } });
    g.onPrepare = (self) => { if (!until) until = self.now + 4000; };
    assert.equal(await g.launch.run(), "loaded");
    assert.equal(g.sent.length, 1);
    assert.ok(g.sent[0] >= until, String(g.sent));
    assert.ok(g.lines.includes("load sent (1)") && !g.lines.includes("load sent (2)"));
});

test("a load the free game lost is sent again, three times at most", async () => {
    const once = saves({ lost: 1 });
    assert.equal(await once.launch.run(), "loaded");
    assert.equal(once.sent.length, 2);
    assert.ok(once.sent[1] - once.sent[0] >= 30000, String(once.sent));
    assert.equal(once.begun, 1);
    assert.ok(once.lines.includes("load (1) was lost: the game never began it"), once.lines.join());
    assert.ok(once.lines.includes("loadGame save7 (2)") && once.lines.includes("load sent (2)"));
    const never = saves({ lost: 99 });
    assert.equal(await never.launch.run(), "failed");
    assert.equal(never.sent.length, 3);
});

test("a load the game began is never sent again, however long its menu stays", async () => {
    for (const reads of [120, 300, 45000]) {
        const g = saves({ reads, opensAfter: 100000 });
        assert.equal(await g.launch.run(), "loaded", String(reads));
        assert.equal(g.sent.length, 1, String(reads));
        assert.equal(g.begun, 1);
        assert.ok(!g.twice);
    }
    const unseen = saves({ seen: false, opensAfter: 100000 });
    assert.equal(await unseen.launch.run(), "loaded");
    assert.equal(unseen.sent.length, 1, "the listener heard what no look saw");
    assert.equal(unseen.listeners.size, 0);
    const stalled = saves({ lost: 99, stall: 12000 });
    assert.equal(await stalled.launch.run(), "failed");
    assert.equal(stalled.sent.length, 1, "a page that stood still may have missed it");
});

test("nothing is sent again once the player opened something or left the menu", async () => {
    const opened = saves({ lost: 99 });
    opened.at = (g) => { if (g.now >= 5000 && g.opens === 1) g.opens = 2; };
    assert.equal(await opened.launch.run(), "failed");
    assert.equal(opened.sent.length, 1);
    const left = saves({ lost: 99 });
    left.at = (g) => { if (g.now >= 5000) g.menu = false; };
    assert.equal(await left.launch.run(), "handed");
    assert.equal(left.sent.length, 1);
    const early = saves({ freeAt: 9000 });
    early.at = (g) => { if (g.now >= 5000 && g.opens === 0) g.opens = 1; };
    assert.equal(await early.launch.run(), "left");
    assert.deepEqual(early.sent, []);
});

test("a menu left while the load still waits gets it when it is back", async () => {
    const g = saves({ freeAt: 9000 });
    g.at = () => { g.menu = g.now < 5000 && g.menu; };
    assert.equal(await g.launch.run(), "skipped");
    assert.deepEqual(g.sent, []);
    g.at = null;
    g.menu = true;
    assert.equal(await g.launch.run(), "loaded");
    assert.equal(g.sent.length, 1);
});

test("a game that doesn't say what it does with its saves, or a room that has this off, gets one load as before", async () => {
    const mute = saves({ lost: 99, readable: false });
    assert.equal(await mute.launch.run(), "failed");
    assert.equal(mute.sent.length, 1);
    assert.ok(mute.lines.some((l) => l.includes("doesn't say whether it is busy with its saves")), mute.lines.join());
    const off = saves({ freeAt: 7000, over: { offs: (name) => name === "load_again" } });
    assert.equal(await off.launch.run(), "failed");
    assert.deepEqual(off.sent.map((at) => at < 7000), [true], "sent at once, and lost as before");
});

test("the page reads the game's own save state", async () => {
    const game = { isBusy: true };
    const w = await wired("Frontend", "mainmenu", { engine: anEngine(), data: { get: (_at, name) => game[name], watch: () => ({ remove() {} }) } });
    await w.pass(1500);
    for (let i = 0; i < 20; i++) await w.pass(100);
    assert.deepEqual(w.loads, []);
    assert.ok(w.lines.includes("save handler busy, waiting"), w.lines.join());
    game.isBusy = false;
    for (let i = 0; i < 6; i++) await w.pass(100);
    assert.deepEqual(w.loads, ["save7"]);
});

test("another screen in the main menu's place is written down by its name", async () => {
    const w = await wired("Frontend", "legal", { engine: anEngine() });
    await w.pass(60000);
    assert.ok(w.lines.includes("no main menu after 60 s, the game shows legal"), w.lines.join());
    const fine = await wired("Frontend", "other", { engine: anEngine() });
    await fine.go("mainmenu");
    await fine.pass(60000);
    assert.ok(!fine.lines.some((l) => l.startsWith("no main menu")));
});

test("a weekend's screens are written down by the game's own names", async () => {
    const w = await wired("RaceWeekend", "weekend", { engine: anEngine() });
    await w.go("other", "PitOptions");
    await w.go("weekend", "Race");
    await w.go("other");
    const said = w.lines.filter((l) => l.startsWith("screen "));
    assert.deepEqual(said, ["screen other (view RaceWeekend, at PitOptions)", "screen weekend (view RaceWeekend, at Race)", "screen other (view RaceWeekend)"]);
});

test("what the launcher didn't hear is told with the next line it hears", async () => {
    const w = await wired("Frontend", "other", { engine: anEngine() });
    w.bridge.silent = true;
    await w.go("legal");
    assert.ok(!w.lines.some((l) => l.includes("screen legal")));
    w.bridge.silent = false;
    await w.go("news");
    assert.equal(w.lines.filter((l) => /^late, \d+ s ago: screen legal/.test(l)).length, 1, w.lines.join());
});

function calmRig(answer, calm = () => true) {
    const w = { posts: [], at: 0, looks: [], stopped: 0 };
    sayCalm({
        now: () => w.at,
        every: (ms, f) => { w.ms = ms; w.looks.push(f); return { remove: () => { w.stopped += 1; } }; },
        post: (p, body) => { w.posts.push([p, plain(body)]); return answer(); },
        calm,
    });
    w.tick = async (ms = w.ms) => { w.at += ms; w.looks.forEach((f) => f()); await null; await null; };
    return w;
}

test("with one start off the page asks once and says no more", async () => {
    for (const answer of [() => Promise.resolve({ ok: true, more: false }), () => Promise.resolve({ ok: true }), () => Promise.reject(new Error("The launcher answered 404."))]) {
        const w = calmRig(answer);
        await new Promise((r) => setImmediate(r));
        assert.equal(w.posts.length, 1);
        assert.equal(w.stopped, 1);
        await w.tick();
        assert.equal(w.posts.length, 1);
    }
});

test("with one start on the page says each second whether the career's home is free, for five minutes", async () => {
    let free = false;
    const w = calmRig(() => Promise.resolve({ ok: true, more: true }), () => free);
    assert.equal(w.ms, 1000);
    await w.tick();
    free = true;
    await w.tick();
    free = false;
    await w.tick();
    assert.deepEqual(w.posts.map(([p, b]) => [p, b.calm]), [["/room/calm", false], ["/room/calm", false], ["/room/calm", true], ["/room/calm", false]]);
    await w.tick(300000);
    await w.tick();
    assert.equal(w.posts.length, 4);
    assert.equal(w.stopped, 1);
});

test("the career's home is not free under the game's own layers, or when they can't be read", () => {
    const layer = (priority, inside = [], children = 1) => ({
        children: Array(children).fill({}),
        getAttribute: () => priority,
        getElementsByClassName: (n) => (inside.includes(n) ? [{}] : []),
    });
    const page = (...layers) => ({ getElementsByClassName: () => [{ children: layers }] });
    assert.equal(underDialog({ getElementsByClassName: () => [] }), true);
    assert.equal(underDialog(page()), false);
    assert.equal(underDialog(page(layer("9"))), false);
    assert.equal(underDialog(page(layer("12"))), false);
    for (const over of [layer("0"), layer("2"), layer("11"), layer("9", ["TutorialComms_root"]), layer("9", ["HelpScreen_root"]), layer(null)])
        assert.equal(underDialog(page(layer("9"), over)), true);
});

test("a load the game never got is failed off the main menu too, and the hub that opens is not the room's", async () => {
    const error = Object.assign(new Error("Another career is opening."), { notSent: true });
    const { launch, calls, state } = rig({ action: "load", slot: "save7" }, { api: () => ({ load: () => { state.menu = false; return Promise.reject(error); } }) });
    assert.equal(await launch.run(), "failed");
    assert.equal(await launch.resume(), "none");
    assert.deepEqual(plain(calls.posts), [["/room/failed", { step: "load", why: "Another career is opening." }]]);
});
