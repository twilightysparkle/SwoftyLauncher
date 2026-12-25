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
async function wired(view, screen) {
    const posts = [], loads = [], heard = [], timers = new Map();
    let factory = null, serial = 0;
    class XMLHttpRequest {
        open(method, url) { this.method = method; this.path = url.replace("http://launcher", ""); }
        send(body) {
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
    factory().wire({
        options: { bridge: "http://launcher" }, screen: at, log: { info() {}, error(e) { throw new Error(e); } },
        events: { on: (_n, fn) => { heard.push(fn); return { remove() { heard.splice(heard.indexOf(fn), 1); } }; } },
        career: { newCareer: () => Promise.resolve({}), loadGame: (slot) => { loads.push(slot); return Promise.resolve(); } },
    });
    await settle();
    return {
        posts, loads,
        async go(id) { at.current = id; heard.slice().forEach((fn) => fn({ id, view })); await settle(); },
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
