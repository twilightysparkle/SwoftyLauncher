// std.career: which career type the player is in. The registry's `careers` list (resolved by the launcher) plus the
// built-in stock type, the active type, the `career` event, the `when.career` test and the launcher bridge's
// career/of lookup for a loaded save. The picker (lib/picker.js) sets the type while New Career runs; a loaded career
// gets its type from the slot the player loaded. The active type returns to stock at the main menu.
define(["require", "exports", "../lib/log", "../lib/quiet", "../lib/http", "../lib/game", "../lib/data"], function (require, exports, log, quiet, http, game, data) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    const STOCK = Object.freeze({ id: "stock", addon: null, addonName: null, key: "stock", name: "F1 Manager 2024", year: 2024, stock: true });
    const LOOKUP_TIMEOUT_MS = 4000;

    let bus = null;
    let types = [];
    let bridge = null;
    let looks = [];
    let rules = [];
    let rulesMayBeOn = true;
    let typeUnknown = false;
    let mountedLook = null;
    let lookSets = [];
    let nativeApi = null;
    let current = { type: STOCK, pending: false };
    let stringRecs = [];
    let imageRecs = [];
    let generation = 0;

    function setup(registry, eventBus) {
        bus = eventBus;
        bridge = registry && registry.bridge && typeof registry.bridge.career === "string" ? registry.bridge.career.replace(/\/+$/, "") : null;
        const lr = registry && registry.records && registry.records["car.look"];
        looks = Array.isArray(lr) ? lr : [];
        const rr = registry && registry.records && registry.records["race.rules"];
        rules = Array.isArray(rr) ? rr : [];
        lookSets = registry && Array.isArray(registry.look_sets) ? registry.look_sets : [];
        mountedLook = registry && typeof registry.look === "string" && registry.look ? registry.look : null;
        const sr = registry && registry.records && registry.records.string;
        stringRecs = Array.isArray(sr) ? sr : [];
        const ir = registry && registry.records && registry.records.image;
        imageRecs = Array.isArray(ir) ? ir : [];
        types = Array.isArray(registry && registry.careers) ? registry.careers.filter((c) => c && typeof c.id === "string" && typeof c.name === "string") : [];
    }

    function teamShort(type, id) {
        if (!type || type.stock || id === undefined || id === null)
            return null;
        const key = "TEAM_" + Number(id);
        for (const rec of stringRecs) {
            if (rec.key !== key)
                continue;
            const when = rec.when || (rec.data && rec.data.when);
            if (!usesCareer(when) || !holds(when, rec.addon, type))
                continue;
            const en = rec.data && rec.data.en;
            if (typeof en === "string" && en)
                return en;
        }
        return null;
    }

    function teamLogo(type, id) {
        if (!type || type.stock || id === undefined || id === null)
            return null;
        const keys = ["team." + Number(id) + ".logo", "team." + Number(id) + ".logo-small", "team." + Number(id) + ".logo-large"];
        for (const key of keys) {
            for (const rec of imageRecs) {
                if (rec.key !== key)
                    continue;
                const when = rec.when || (rec.data && rec.data.when);
                if (!usesCareer(when) || !holds(when, rec.addon, type))
                    continue;
                const file = rec.data && rec.data.file;
                if (typeof file === "string" && file && file.indexOf("..") < 0)
                    return { addon: rec.addon, file: file.replace(/\\/g, "/").replace(/^\/+/, "").replace(/^\.\//, "") };
            }
        }
        return null;
    }

    function list() {
        return [STOCK].concat(types);
    }

    function find(id) {
        if (id === undefined || id === null || id === "stock")
            return STOCK;
        return types.find((t) => t.id === id) || null;
    }

    function hasTypes() {
        return types.length > 0;
    }

    function snapshot() {
        const t = current.type;
        return { id: t.id, addon: t.addon, key: t.key, name: t.name, year: t.year, stock: !!t.stock, pending: current.pending };
    }

    function set(id, pending, changed, keep) {
        const type = find(id) || STOCK;
        const next = { type, pending: !!pending && !type.stock };
        typeUnknown = false;
        if (!keep && (next.pending || type.stock))
            loadedMarker = null;
        if (!changed && next.type === current.type && next.pending === current.pending)
            return;
        current = next;
        generation++;
        log.core.info("career: " + type.id + (next.pending ? " (pending)" : ""));
        if (bus)
            bus.emit("career", snapshot());
    }

    function reset() {
        set("stock", false);
    }

    function matches(entry, addon, type) {
        if (typeof entry !== "string")
            return false;
        const t = type || current.type;
        if (t.stock)
            return entry === "stock";
        if (entry === t.id)
            return true;
        return entry.indexOf("/") < 0 && entry === t.key && addon === t.addon;
    }

    function holds(when, addon, type) {
        if (!when || when.career === undefined || when.career === null)
            return true;
        const wanted = Array.isArray(when.career) ? when.career : [when.career];
        return wanted.some((entry) => matches(entry, addon, type)) && saveHas(when.save_has, type);
    }

    function saveHas(table, type) {
        if (!table || current.pending || !loadedMarker || (type && type !== current.type))
            return true;
        return loadedMarker.has.includes(table);
    }

    function usesCareer(when) {
        return !!when && typeof when === "object" && when.career !== undefined && when.career !== null;
    }

    function ask(path) {
        if (!bridge)
            return Promise.resolve(null);
        return http.request("GET", bridge + path, undefined, LOOKUP_TIMEOUT_MS).then((reply) => {
            if (reply.status !== 200 || !reply.json) {
                log.core.warn("career bridge " + path + " answered " + reply.status);
                return null;
            }
            return reply.json;
        }, (err) => {
            log.core.warn("career bridge " + path + " failed: " + (err && err.message));
            return null;
        });
    }

    const LOOKUP_TRIES = 3;
    const LOOKUP_RETRY_MS = 700;

    function progressiveOf(answer) {
        let p = answer ? answer.progressive : null;
        if (typeof p === "string") {
            try {
                p = JSON.parse(p);
            }
            catch (e) {
                return null;
            }
        }
        if (!p || typeof p !== "object" || !(Number(p.start) > 0))
            return null;
        return { start: Number(p.start), settings: p.settings && typeof p.settings === "object" ? p.settings : {}, applied: p.applied === undefined ? null : p.applied };
    }

    let loadedMarker = null;

    function resolveLoaded(slot, given) {
        if (!hasTypes())
            return Promise.resolve();
        const started = generation;
        const path = slot === undefined || slot === null ? "/of" : "/of?slot=" + encodeURIComponent(String(slot));
        const attempt = (n) => ask(path).then((answer) => (answer || n >= LOOKUP_TRIES ? answer : new Promise((resolve) => setTimeout(resolve, LOOKUP_RETRY_MS)).then(() => attempt(n + 1))));
        return attempt(1).then((answer) => {
            if ((started !== generation && current.pending) || (given && given()))
                return;
            if (!answer)
                log.core.warn("career: the launcher gave no answer for " + path + " after " + LOOKUP_TRIES + " tries, so the career is taken as stock");
            const id = answer && typeof answer.career === "string" ? answer.career : "stock";
            const had = String(loadedMarker && loadedMarker.has);
            // A Progressive career keeps its marker even where its type is none of the list's, as in the game's own 2024.
            const marked = (find(id) && !find(id).stock) || (id !== "stock" && progressiveOf(answer));
            loadedMarker = answer && marked ? { year: Number(answer.year) || 0, progressive: progressiveOf(answer), has: Array.isArray(answer.has) ? answer.has : [], moved: Array.isArray(answer.moved) ? answer.moved : [] } : null;
            set(find(id) ? id : "stock", false, had !== String(loadedMarker && loadedMarker.has), !!loadedMarker);
            typeUnknown = !answer;
        });
    }

    const slots = new Map();

    const asking = new Map();
    let queue = Promise.resolve();

    function lookup(slot) {
        const key = String(slot);
        if (slots.has(key))
            return Promise.resolve(slots.get(key));
        if (asking.has(key))
            return asking.get(key);
        const run = () => ask("/of?slot=" + encodeURIComponent(key)).then((answer) => {
            const info = answer ? { career: String(answer.career || "stock"), year: Number(answer.year) || 0, day: Number(answer.day) || 0, stock: !answer.career || answer.career === "stock", progressive: progressiveOf(answer) } : null;
            if (info)
                slots.set(key, info);
            return info;
        });
        const result = queue.then(run, run);
        queue = result.catch(() => null);
        const done = () => { asking.delete(key); };
        result.then(done, done);
        asking.set(key, result);
        return result;
    }

    function cached(slot) {
        return slots.get(String(slot)) || null;
    }

    function forget(slot) {
        if (slot === undefined)
            slots.clear();
        else
            slots.delete(String(slot));
    }

    function start(slot, type, since) {
        if (!bridge)
            return Promise.reject(new Error("the launcher's career bridge is not available"));
        const body = { career: (type || current.type).id, slot: slot === undefined ? null : slot };
        if (typeof since === "number")
            body.since = since;
        return http.request("POST", bridge + "/start", JSON.stringify(body), 60000).then((reply) => {
            if (reply.status !== 200) {
                const err = http.failure(reply);
                err.code = reply.json && reply.json.code ? reply.json.code : null;
                if (err.code === "start_failed" && reply.json.error)
                    err.message = String(reply.json.error);
                err.slot = reply.json && typeof reply.json.slot === "string" ? reply.json.slot : null;
                throw err;
            }
            if (reply.json && Array.isArray(reply.json.repairs))
                for (const line of reply.json.repairs)
                    log.core.warn("career start: the launcher's check of the season: " + line);
            if (reply.json && Array.isArray(reply.json.notes))
                for (const line of reply.json.notes)
                    log.core.info("career start: launcher: " + line);
            return reply.json;
        });
    }

    function pendingGet() {
        return ask("/pending").then((p) => (p && typeof p === "object" ? p : null));
    }

    const PENDING_WAIT_MS = 30000;

    // The launcher answers one request at a time, so while it writes a season into a save it answers nothing else. Tells
    // that silence from "nothing pending" and asks again: null is nothing, undefined is no answer in all that time.
    // `silent` is called after the first question without an answer.
    function pendingAnswer(silent) {
        if (!bridge)
            return Promise.resolve(null);
        const until = Date.now() + PENDING_WAIT_MS;
        const attempt = () => http.request("GET", bridge + "/pending", undefined, LOOKUP_TIMEOUT_MS).then((reply) => reply.status === 200 ? { p: reply.json && typeof reply.json === "object" ? reply.json : null } : null, () => null).then((answer) => {
            if (answer)
                return answer.p;
            if (silent)
                silent();
            if (Date.now() >= until) {
                log.core.warn("career bridge /pending gave no answer in " + PENDING_WAIT_MS / 1000 + " s, so no season start is taken to be waiting");
                return undefined;
            }
            return pause(1000).then(attempt);
        });
        return attempt();
    }

    function pendingPut(state) {
        if (!bridge)
            return Promise.resolve(null);
        const body = JSON.stringify(Object.assign({ career: null, team: null, slot: null, stage: null, why: null, since: null }, state || {}));
        return http.request("POST", bridge + "/pending", body, LOOKUP_TIMEOUT_MS).then((reply) => {
            if (reply.status !== 200)
                log.core.warn("career bridge /pending answered " + reply.status);
            return reply.json;
        }, (err) => {
            log.core.warn("career bridge /pending failed: " + (err && err.message));
            return null;
        });
    }

    function setNative(handle) {
        nativeApi = handle;
    }

    function rulesCall(method, args) {
        return nativeReady().then(() => Promise.race([
            nativeApi.call("race.rules", method, args),
            new Promise((resolve) => setTimeout(() => resolve({ status: "unavailable", reason: "no answer from the native side", result: null }), NATIVE_WAIT_MS * 2)),
        ]));
    }

    function applyRules(type) {
        if (!rules.length || !nativeApi)
            return Promise.resolve(false);
        const mine = type && !type.stock ? rules.filter((r) => r.data && holds(r.data.when || r.when, r.addon, type)) : [];
        if (!mine.length)
            return restoreRules();
        const args = {
            drs: !mine.some((r) => r.data.drs === false),
            ers: !mine.some((r) => r.data.ers === false),
        };
        return rulesCall("set", args).then((reply) => {
            rulesMayBeOn = true;
            if (reply.status !== "ok")
                log.core.info("race.rules.set: " + reply.status + (reply.reason ? " (" + reply.reason + ")" : "") + ", stock race rules");
            return reply.status === "ok";
        }).catch((e) => {
            log.core.info("race.rules.set failed: " + (e && e.message));
            return false;
        });
    }

    function restoreRules() {
        if (!rules.length || !nativeApi || !rulesMayBeOn || typeUnknown)
            return Promise.resolve(false);
        return rulesCall("restore", null).then((reply) => {
            if (reply.status === "ok")
                rulesMayBeOn = false;
            else
                log.core.warn("race.rules.restore: " + reply.status + (reply.reason ? " (" + reply.reason + ")" : ""));
            return reply.status === "ok";
        }).catch((e) => {
            log.core.warn("race.rules.restore failed: " + (e && e.message));
            return false;
        });
    }

    function applyLooks(type) {
        return applyRules(type).then(() => applyCarLooks(type));
    }

    function applyCarLooks(type) {
        if (!looks.length || !nativeApi || !type || type.stock)
            return Promise.resolve(false);
        return nativeReady().then(() => {
            const mine = looks.filter((r) => r.data && Array.isArray(r.data.writes) && holds(r.data.when || r.when, r.addon, type));
            if (!mine.length)
                return false;
            const writes = [];
            for (const r of mine)
                for (const w of r.data.writes)
                    writes.push(w);
            return nativeBounded("set", { set: String(mine[0].data.set || type.key), writes, follow: true }).then((reply) => {
                if (reply.status !== "ok")
                    log.core.info("career.looks.set: " + reply.status + (reply.reason ? " (" + reply.reason + ")" : "") + ", stock cars");
                return reply.status === "ok";
            });
        }).catch((e) => {
            log.core.info("career.looks.set failed: " + (e && e.message));
            return false;
        });
    }

    const NATIVE_WAIT_MS = 4000;

    function nativeReady() {
        return Promise.race([Promise.resolve(nativeApi.ready).catch(() => false), new Promise((resolve) => setTimeout(resolve, NATIVE_WAIT_MS))]);
    }

    function nativeBounded(method, args) {
        return Promise.race([
            nativeApi.call("career.looks", method, args),
            new Promise((resolve) => setTimeout(() => resolve({ status: "unavailable", reason: "no answer from the native side", result: null }), NATIVE_WAIT_MS * 2)),
        ]);
    }

    function nativeCall(method, args) {
        return nativeReady().then(() => nativeBounded(method, args));
    }

    let stuck = false;
    const RESTORE_RETRY_MS = 500;

    function restoreOnce() {
        return nativeCall("restore", null).then(
            (reply) => ({ status: String((reply && reply.status) || "failed"), reason: reply && reply.reason }),
            (e) => ({ status: "failed", reason: e && e.message }));
    }

    function restoreLooks() {
        return restoreRules().then(() => restoreCarLooks());
    }

    function restoreCarLooks() {
        if (!looks.length || !nativeApi)
            return Promise.resolve("unavailable");
        return restoreOnce().then((first) => {
            if (first.status !== "failed")
                return first;
            log.core.warn("career.looks.restore failed" + (first.reason ? " (" + first.reason + ")" : "") + ", trying once more");
            return new Promise((resolve) => setTimeout(resolve, RESTORE_RETRY_MS)).then(restoreOnce);
        }).then((last) => {
            stuck = last.status === "failed";
            if (stuck)
                log.core.error("career.looks.restore still failing: " + (last.reason || "failed"));
            return last.status;
        });
    }

    function looksStuck() {
        return stuck;
    }

    // `given` says that the load was given up meanwhile: it then changes nothing more, and takes back cars it still set.
    function prepareLoad(slot, given) {
        if (!hasTypes())
            return Promise.resolve(true);
        const gone = () => !!given && given();
        const wait = current.pending ? Promise.resolve() : resolveLoaded(slot, given);
        return wait.then(() => {
            if (gone())
                return null;
            return current.type.stock ? restoreLooks() : applyLooks(current.type);
        }).then(() => {
            if (gone() && !(loading && !loading.dropped) && current.type.stock)
                return restoreLooks();
            return null;
        }).then(() => !(current.type.stock && stuck));
    }


    const SAVE_SETTLE_MS = 2000;
    const SLOT_WAIT_MS = 6000;
    const MENU_WAIT_MS = 20000;
    const LOAD_WAIT_MS = 5000;
    const LOAD_QUIET_MS = 15000;
    const CARS_WAIT_MS = 16000;
    const LOAD_NOTICE_MS = 1500;
    const LOAD_TRIES = 3;
    const LOOK_TITLE = "Season cars";

    function scopedSets(id) {
        return lookSets.filter((l) => l.career === id || l.addon + "/" + l.career === id).map((l) => l.addon + "/" + l.set).sort().join(",");
    }

    function lookMismatch(type, opts) {
        if (mountedLook === null || !lookSets.length || !type)
            return null;
        const mounted = scopedSets(mountedLook);
        if (scopedSets(type.id) === mounted)
            return null;
        if (opts && opts.creating)
            return "This career uses the " + type.name + " cars. Once it's created, save it, close the game and press Play in the launcher again.";
        const was = mounted ? find(mountedLook) : STOCK;
        return "This career uses the " + type.name + " cars, but the " + (was ? was.name : mountedLook) + " cars were loaded when you pressed Play. Save, close the game and press Play again to load them.";
    }

    const STUCK_TITLE = "Season cars";
    const STUCK_MESSAGE = "Season cars couldn't be switched back. Restart the game to play a stock career.";
    const DIFFICULTY = { veryeasy: 0, easy: 1, medium: 2, hard: 3, veryhard: 4 };
    const STEPS = ["quit", "start", "load"];

    let ui = null;
    let cover = null;
    let calls = {};
    let flowing = false;
    let bypass = false;
    let mods = null;

    function setCalls(overrides) {
        calls = Object.assign({}, calls, overrides || {});
    }

    function registerUi(hooks) {
        ui = hooks || null;
    }

    function registerCover(hooks) {
        cover = hooks || null;
    }

    function uncover() {
        if (cover)
            cover.hide();
    }

    function isFlowing() {
        return flowing || isWaiting();
    }

    const START_WAIT_MS = 30000;
    const START_STAGES = ["quit", "start", "born-quit", "born-start"];

    let startAsk = null;
    let askingStart = false;
    let startHeard = Promise.resolve();
    let waiting = null;
    let loadSent = 0;
    let opening = false;
    // Whether a career load waits for its season cars as long as CARS_WAIT_MS, says so, and is given up when the player goes
    // back or picks another career. Off, it goes out after LOAD_WAIT_MS with whatever cars are set by then.
    let waitsForCars = false;
    // The career load that waits for its season cars, or the last one passed on: { key, show, wanted, sentAt, dropped, stale, promise }.
    // Never set while loads don't wait for them.
    let loading = null;

    // Something else opens a career from this page. A season start the launcher tells of only after that stays with the
    // launcher: the save it writes may be the one being read, and the career's hub goes back for it once.
    function opensCareer() {
        opening = true;
    }

    let forgetting = null;

    // A new career that was left before its first save keeps the launcher waiting for its hub. The next hub is another
    // career's, which would be saved again and get the season, so the wait ends as soon as that one is opened.
    function forgetCreated() {
        if (!forgetting)
            forgetting = pendingGet().then((p) => {
                if (!p || p.stage !== "created")
                    return null;
                log.core.info("career start: " + p.career + " was left before its first save, another career is being opened");
                return pendingPut(null);
            }).catch((e) => {
                log.core.warn("career start: couldn't ask for a new career that was left: " + (e && e.message));
                return null;
            }).then(() => { forgetting = null; });
        return forgetting;
    }

    // The player went back to the main menu, or chose something else. A load the player started is given up; a room's
    // load goes on after a menu change, with its season cars set again.
    function dropLoad(everything) {
        if (!loading || loading.sentAt)
            return false;
        if (loading.show || everything) {
            const old = loading;
            log.core.info("career: " + old.key + " was still waiting for its season cars and is given up");
            old.dropped = true;
            loading = null;
            opening = false;
            if (old.show && ui && ui.opening)
                ui.opening(false);
            old.giveUp(notSent(old.key + " was given up before it was sent"));
            return true;
        }
        loading.stale = true;
        return false;
    }

    // An error that says the game was never told to open the save, so whatever opens next is another career.
    function notSent(message) {
        const e = new Error(message);
        e.notSent = true;
        return e;
    }

    // `absent`: a full search had found no native side before the load, whose own search hides that again. There are then no
    // season cars to wait for.
    function loadWait(absent) {
        const started = Date.now();
        const look = () => {
            const passed = Date.now() - started;
            if (passed >= CARS_WAIT_MS || (passed >= LOAD_WAIT_MS && (absent || (nativeApi && nativeApi.state === "absent"))))
                return true;
            return pause(250).then(look);
        };
        return look();
    }

    function isOpening() {
        return opening;
    }

    function isWaiting() {
        return !!waiting && Date.now() < waiting.until;
    }

    // Asks the launcher once per page whether a season start goes on at this main menu. Until runStart takes it over, or
    // stopWaiting gives it up, it counts as flowing, so nothing else opens the save it is still writing. A launcher that
    // is silent is asked on, but holds the menu only for the first question.
    function waitingStart() {
        if (!startAsk) {
            askingStart = true;
            let heard = null;
            startHeard = new Promise((resolve) => { heard = () => { askingStart = false; resolve(); }; });
            startAsk = pendingAnswer(heard).then((p) => {
                const type = p && p.career ? find(p.career) : null;
                if (!opening && type && !type.stock && START_STAGES.indexOf(p.stage) >= 0)
                    waiting = { type, until: Date.now() + START_WAIT_MS };
                heard();
                return p;
            });
        }
        return startAsk;
    }

    function stopWaiting() {
        waiting = null;
    }

    // Gives a start up that this page can't run, so whoever waits for a room's new career hears of it.
    function dropStart(why) {
        stopWaiting();
        return waitingStart().then((p) => {
            stopWaiting();
            return p && (p.stage === BORN_QUIT || p.stage === BORN_START) ? bornFailed({ id: p.career }, p.team, p.slot, why) : null;
        });
    }

    // "clear", "running" while a season start owns the menu, or "unknown" while the launcher is still being asked.
    function startState() {
        if (isFlowing() || (loadSent && Date.now() - loadSent < LOAD_QUIET_MS))
            return "running";
        return askingStart ? "unknown" : "clear";
    }

    function startClear(what) {
        return startHeard.then(() => {
            if (startState() !== "running")
                return true;
            log.core.warn("career start: " + what + " came while the season is being put in, it is not passed on");
            return false;
        });
    }

    function isBypassing() {
        return bypass;
    }

    function modules() {
        if (!mods)
            mods = game.loadAll(["common/core/Engine", "project/utils/FrontendNavigation", "project/data/FrontendScreens"]).then((loaded) => {
                const out = { Engine: loaded["common/core/Engine"], Nav: loaded["project/utils/FrontendNavigation"], Screens: loaded["project/data/FrontendScreens"] };
                if (!out.Engine)
                    throw new Error("the game's Engine module is not loaded");
                return out;
            });
        return mods;
    }

    function pause(ms) {
        return new Promise((resolve) => setTimeout(resolve, ms));
    }

    const SLOT_GUESSES = ["autoSave", "autosave"].concat(Array.from({ length: 24 }, (_, i) => "save" + i)).concat(Array.from({ length: 24 }, (_, i) => String(i)));

    const SLOT_SCAN_MAX = 1024;
    const SLOT_SCAN_GAP = 8;

    function slotKeys() {
        const out = {};
        const keys = new Set();
        try {
            for (const k of data.children(["Save", "Saves"], { prop: "slotName", limit: 256 }))
                keys.add(String(k));
        }
        catch (e) {
            log.core.warn("career: the saves list has no children read: " + e);
        }
        let gap = 0;
        for (let i = 0; i < SLOT_SCAN_MAX && gap < SLOT_SCAN_GAP; ++i) {
            if (data.get(["Save", "Saves", String(i)], "slotName", undefined) !== undefined) {
                keys.add(String(i));
                gap = 0;
            }
            else
                ++gap;
        }
        for (const k of SLOT_GUESSES)
            keys.add(k);
        for (const key of keys) {
            const slot = data.get(["Save", "Saves", key], "slotName", null);
            if (slot)
                out[String(slot)] = data.get(["Save", "Saves", key], "modificationTime", null);
        }
        return out;
    }

    function slotNames() {
        return Object.keys(slotKeys());
    }

    function waitFreshSlot(before, since) {
        const until = Date.now() + SLOT_WAIT_MS;
        const look = async () => {
            const now = slotKeys();
            const changed = Object.entries(now)
                .filter(([slot, value]) => !(slot in before) || JSON.stringify(value) !== JSON.stringify(before[slot]));
            // Save-list rows can reappear during a refresh. Check the file clock
            // that the Launcher uses to validate the season conversion.
            const checked = await Promise.all(changed.map(async ([slot]) => {
                const answer = await ask("/mtime?slot=" + encodeURIComponent(slot));
                return { slot, mtime: answer?.mtime };
            }));
            const fresh = checked.filter(({ mtime }) => Number.isFinite(mtime) && mtime >= since)
                .sort((a, b) => b.mtime - a.mtime);
            const picked = fresh.find(({ slot }) => !(slot in before)) || fresh[0];
            if (picked)
                return picked.slot;
            if (Date.now() > until)
                return null;
            return pause(250).then(look);
        };
        return look();
    }

    function quitToMenu(M) {
        const step = (what) => { log.core.info("quit to menu: " + what); };
        if (!M.Nav || !M.Screens)
            return dayDone(M, step).then(() => { sendRaw(M, "QuitGame"); });
        return dayDone(M, step).then(() => new Promise((resolve, reject) => {
            quiet.hold("quit to menu");
            const timer = setTimeout(() => { M.Nav.onChange.remove(watch); quiet.release("quit to menu"); reject(new Error("the game did not return to the main menu")); }, MENU_WAIT_MS);
            const watch = (change) => {
                if (change.screenID === M.Screens.ScreenID.MainMenu) {
                    clearTimeout(timer);
                    M.Nav.onChange.remove(watch);
                    quiet.release("quit to menu");
                    resolve();
                }
            };
            M.Nav.onChange.add(watch);
            M.Engine.sendEvent("QuitGame");
        }));
    }

    const DAY_END_QUIET_MS = 1000;
    const DAY_END_CAP_MS = 60000;
    const DAY_STATE_MS = 1000;

    function hudAdvancing() {
        return data.get(["MainHud"], "advancing", false) === true;
    }

    function nativeAdvancing() {
        if (!nativeApi)
            return Promise.resolve(false);
        return Promise.race([
            Promise.resolve().then(() => nativeApi.call("game", "state", null)).then(
                (reply) => !!(reply && reply.status === "ok" && reply.result && reply.result.advancing === true), () => false),
            new Promise((resolve) => setTimeout(() => resolve(false), DAY_STATE_MS)),
        ]);
    }

    function advancingNow() {
        return hudAdvancing() ? Promise.resolve(true) : nativeAdvancing();
    }

    // QuitGame while days advance tears the career down under the day the game is simulating on a pool thread, which
    // holds the database: the AI manager's end of play reads the day off its owner thread (a null statement at
    // +146d9d4) and the day's DayEnd pass then calls into AI objects the teardown freed (+235c3d9). Press Stop and
    // let the day in progress end first, as the game's own Stop does.
    function dayDone(M, step) {
        const started = Date.now();
        let stopped = false;
        let clearSince = null;
        const look = () => advancingNow().then((busy) => {
            const now = Date.now();
            if (!busy && !stopped)
                return { ok: true, ms: now - started };
            if (busy) {
                clearSince = null;
                if (!stopped) {
                    stopped = true;
                    step("days are advancing, pressing Stop and waiting for the day in progress to end (cap " + DAY_END_CAP_MS + " ms)");
                    sendRaw(M, "AdvanceToNextEvent");
                }
            }
            else if (clearSince === null)
                clearSince = now;
            if (clearSince !== null && now - clearSince >= DAY_END_QUIET_MS)
                return { ok: true, ms: now - started };
            if (now - started >= DAY_END_CAP_MS)
                return { ok: false, ms: now - started };
            return pause(QUIET_TICK_MS).then(look);
        });
        return look().then((r) => {
            if (stopped)
                step(r.ok ? "the day ended after " + r.ms + " ms" : "days still advance after " + r.ms + " ms, quitting anyway");
            return r;
        });
    }

    function sendRaw(M, name, arg) {
        bypass = true;
        try {
            if (arg === undefined)
                M.Engine.sendEvent(name);
            else
                M.Engine.sendEvent(name, arg);
        }
        finally {
            bypass = false;
        }
    }

    function difficulty(value) {
        if (typeof value === "number")
            return value;
        return DIFFICULTY[String(value || "").toLowerCase().replace(/[^a-z]/g, "")];
    }

    function applySettings(M, settings) {
        const s = settings || {};
        if (typeof s.firstName === "string" && s.firstName)
            sendRaw(M, "PlayerFirstNameChange", s.firstName);
        if (typeof s.lastName === "string" && s.lastName)
            sendRaw(M, "PlayerLastNameChange", s.lastName);
        if (s.guidance !== undefined) {
            const index = s.guidance ? 0 : 1;
            try {
                if (M.Engine.isCoherentPlayer && M.Engine.isCoherentPlayer() && data.raw())
                    data.raw().setValue(["Frontend"], "firstTimeGuidance", Boolean(index));
            }
            catch (e) { }
            sendRaw(M, "ChangeFirstTimeGuidance", index);
        }
        const design = difficulty(s.carDevelopment);
        if (design !== undefined)
            sendRaw(M, "ChangeCarDevDesignExpertiseGainDifficulty", design);
        const race = difficulty(s.raceAI);
        if (race !== undefined)
            sendRaw(M, "ChangeRaceSimAIDifficulty", race);
    }

    let hubReached = false;
    let createTimer = null;

    function overlay(show, state) {
        if (state && state.error && hubReached && !flowing) {
            log.core.warn("career: not showing an error overlay over the hub: " + state.error);
            return;
        }
        if (show && ui && ui.overlay)
            ui.overlay(state);
    }

    function endCreateWait() {
        if (createTimer !== null) {
            clearTimeout(createTimer);
            createTimer = null;
        }
    }

    const CREATE_WAIT_MS = 120000;
    const HUB_WAIT_MS = 90000;
    const HUB_SETTLE_MS = 2500;
    const SAVE_TRIES = 4;
    const BORN_QUIT = "born-quit";
    const BORN_START = "born-start";
    const BORN_LOAD = "born-load";
    const BORN_LOADED = "born-loaded";
    const BORN_FAILED = "born-failed";
    const BORN_STEPS = [BORN_QUIT, BORN_START, BORN_LOAD];
    let createdResult = null;
    let createdFailure = null;
    let createdWaiters = [];

    const BEGIN_TRIES = 3;
    const BEGIN_RETRY_MS = 600;

    function bridgeAddress() {
        const m = bridge ? /^https?:\/\/([^/]+)\//.exec(bridge) : null;
        return m ? m[1] : "127.0.0.1";
    }

    function beginCreate(type, team) {
        const id = type && !type.stock ? type.id : "stock";
        if (!bridge)
            return Promise.reject(new Error("the launcher's career bridge is not available, so the new career could not be tracked across the view switch"));
        const body = JSON.stringify({ career: id, team: team === undefined || team === null ? null : Number(team), slot: null, stage: "created" });
        const attempt = (n) => http.request("POST", bridge + "/pending", body, LOOKUP_TIMEOUT_MS).then((reply) => {
            if (reply.status === 200)
                return reply.json;
            throw Object.assign(new Error("status " + reply.status), { status: reply.status });
        }).catch((err) => {
            if (n < BEGIN_TRIES) {
                log.core.warn("career bridge /pending try " + n + " failed (" + (err && err.message) + "), trying again");
                return pause(BEGIN_RETRY_MS).then(() => attempt(n + 1));
            }
            const status = err && err.status !== undefined ? err.status : null;
            const unreachable = status === null || status === 0 || status === 404;
            log.core.error("career bridge /pending failed after " + n + " tries (" + (err && err.message) + ") at " + bridgeAddress());
            throw new Error(unreachable
                ? "the launcher's career bridge did not answer at " + bridgeAddress() + " (" + (status === null ? (err && err.message) : status) + "). Keep Swofty Launcher open, start the game from its Play button and try again; a game started from Steam or Epic directly cannot make a season career. If you did start it with Play, a VPN or proxy on this PC can keep the game from reaching the launcher, so turn it off and try again"
                : "the launcher's career bridge refused the new career (" + status + ")");
        });
        return attempt(1);
    }

    function created() {
        if (createdFailure)
            return Promise.reject(createdFailure);
        if (createdResult)
            return Promise.resolve(createdResult);
        return new Promise((resolve, reject) => createdWaiters.push({ resolve, reject }));
    }

    function finishCreated(result, failure) {
        endCreateWait();
        if (failure)
            createdFailure = failure;
        else
            createdResult = result;
        const waiters = createdWaiters;
        createdWaiters = [];
        for (const w of waiters) {
            if (failure)
                w.reject(failure);
            else
                w.resolve(result);
        }
        if (bus && !failure)
            bus.emit("career.created", result);
    }

    function waitHubLive(team) {
        const until = Date.now() + HUB_WAIT_MS;
        const look = () => {
            const playing = Number(data.get(["Teams"], "playerTeamID", 0));
            if (playing > 0 && (!team || playing === Number(team)))
                return Promise.resolve(true);
            if (Date.now() > until)
                return Promise.resolve(false);
            return pause(500).then(look);
        };
        return look();
    }

    function saveFresh(M, since) {
        const attempt = (n) => {
            const before = slotKeys();
            const began = Date.now();
            sendRaw(M, "NewSave");
            return pause(SAVE_SETTLE_MS).then(() => waitFreshSlot(before, since)).then((slot) => {
                log.core.info("career created: NewSave try " + n + ", " + Object.keys(before).length + " save(s) before, " + (slot ? "found " + slot : "no new save") + " after " + (Date.now() - began) + " ms");
                if (slot || n >= SAVE_TRIES)
                    return slot;
                log.core.warn("career created: NewSave made no slot, trying again");
                return attempt(n + 1);
            });
        };
        return attempt(1);
    }

    function seasonFailed(why) {
        const failure = new Error(why);
        failure.step = "season";
        finishCreated(null, failure);
        return pendingPut(null).then(() => null);
    }

    const SEASON_WAIT_MS = 20000;

    function waitSeason(type, slot) {
        const until = Date.now() + SEASON_WAIT_MS;
        const look = () => ask("/of?slot=" + encodeURIComponent(slot)).then((of) => {
            if (of && of.career === type.id)
                return true;
            return Date.now() > until ? false : pause(1000).then(look);
        });
        return look();
    }

    // The hub opened while the season start was still at the main menu: the career in the game is the one from before the
    // season, and the save on disk is the season's or about to be. It is left unsaved, and the start goes on at the main
    // menu once more. `why` in the kept stage marks that second try.
    function seasonMissed(p) {
        const type = p.career ? find(p.career) : null;
        const slot = typeof p.slot === "string" ? p.slot : null;
        if (!type || type.stock || !slot)
            return seasonFailed("the season career lost its slot or type on the way to the hub");
        const why = "the career is saved in " + slot + ", but it opened without its " + type.year + " season";
        if (p.why) {
            log.core.error("career created: " + why + " again");
            return seasonFailed(why);
        }
        log.core.warn("career created: " + why + ", going back to the main menu to load it once more");
        const team = typeof p.team === "number" ? p.team : null;
        const since = typeof p.since === "number" ? p.since : null;
        return pendingPut({ career: type.id, team, slot, stage: BORN_START, since, why })
            .then(() => Promise.all([modules(), p.stage === BORN_START ? waitSeason(type, slot) : false]))
            .then(([M, ready]) => {
                if (!ready)
                    log.core.warn("career created: " + slot + " still isn't the season, the main menu puts it in");
                finishCreated({ slot, career: type.id, seasoned: false });
                settleThenQuit(M, slot);
                return { slot };
            });
    }

    function finishSeasoned(p) {
        const type = p.career ? find(p.career) : null;
        const slot = typeof p.slot === "string" ? p.slot : null;
        const fail = seasonFailed;
        if (!type || type.stock || !slot)
            return fail("the season career lost its slot or type on the way to the hub");
        log.core.info("career created: " + type.id + " loaded from " + slot + ", checking the season");
        return ask("/of?slot=" + encodeURIComponent(slot)).then((of) => {
            if (!of || of.career !== type.id)
                return fail("the saved career is not the " + type.year + " season (" + (of && of.career) + ")");
            finishCreated({ slot, career: type.id, seasoned: true });
            return pendingPut(null).then(() => ({ slot }));
        });
    }

    function seasonFlow() {
        if (!bridge)
            return Promise.resolve({ state: "none" });
        return pendingAnswer().then((p) => {
            if (p === undefined)
                throw new Error("the launcher didn't say whether a season is still being put in");
            const stage = p && typeof p.stage === "string" ? p.stage : "";
            if (stage.indexOf("born-") !== 0)
                return { state: "none" };
            if (stage !== BORN_FAILED)
                return { state: "running", stage, ended: new Promise((resolve) => bornEnds.push((end) => resolve(pendingPut(null).then(() => end)))) };
            return pendingPut(null).then(() => ({ state: "failed", why: String(p.why || "the season could not be applied") }));
        });
    }

    const QUIET_SAVE_MS = 3000;
    const QUIET_HUB_MS = 2000;
    const QUIET_CAP_MS = 30000;
    const DRAIN_CAP_MS = 5000;
    const QUIET_TICK_MS = 250;
    const QUIT_DELAY_MS = 400;
    const START_SETTLE_MS = 1000;
    const START_SETTLE_CAP_MS = 15000;

    function slotPrint(slot) {
        const v = data.getMany(["Save", "Saves", slot], ["modificationTime", "dataSize"]);
        return JSON.stringify([v.modificationTime === undefined ? null : v.modificationTime, v.dataSize === undefined ? null : v.dataSize]);
    }

    function savePrint() {
        const v = data.getMany(["Save"], ["savingState", "isBusy"]);
        return JSON.stringify([v.savingState === undefined ? null : v.savingState, v.isBusy === undefined ? null : v.isBusy]);
    }

    function hubPrint(slot) {
        return JSON.stringify([savePrint(), slotPrint(slot), data.get(["Teams"], "playerTeamID", 0), hudAdvancing()]);
    }

    function stable(read, quietMs, capMs, idle) {
        const started = Date.now();
        let last = read();
        let since = Date.now();
        const look = () => {
            const now = Date.now();
            const seen = read();
            if (seen !== last) {
                last = seen;
                since = now;
            }
            if (now - since >= quietMs && (!idle || idle()))
                return Promise.resolve({ ok: true, ms: now - started });
            if (now - started >= capMs)
                return Promise.resolve({ ok: false, ms: now - started });
            return pause(QUIET_TICK_MS).then(look);
        };
        return look();
    }

    function drainLoopback() {
        const started = Date.now();
        const look = () => {
            const s = http.stats();
            if (!s.waiting && !s.active)
                return Promise.resolve({ ok: true, ms: Date.now() - started });
            if (Date.now() - started >= DRAIN_CAP_MS)
                return Promise.resolve({ ok: false, ms: Date.now() - started, waiting: s.waiting, active: s.active });
            return pause(100).then(look);
        };
        return look();
    }

    function releaseAtMenu(M, name) {
        if (!M || !M.Nav || !M.Nav.onChange || !M.Screens || !M.Screens.ScreenID)
            return;
        const watch = (change) => {
            if (change && change.screenID === M.Screens.ScreenID.MainMenu) {
                M.Nav.onChange.remove(watch);
                quiet.release(name);
            }
        };
        M.Nav.onChange.add(watch);
    }

    function settleBeforeStart(slot) {
        if (!slot)
            return Promise.resolve();
        const idle = () => data.get(["Save"], "isBusy", false) !== true;
        return stable(() => slotPrint(slot) + savePrint(), START_SETTLE_MS, START_SETTLE_CAP_MS, idle).then((r) => {
            log.core.info(r.ok ? "career start: save settled after " + r.ms + " ms (" + slot + " " + slotPrint(slot) + ")" : "career start: settle capped after " + r.ms + " ms (" + slot + " " + slotPrint(slot) + " " + savePrint() + "), starting anyway");
        }).catch((e) => {
            log.core.warn("career start: the post-quit settle failed, starting anyway", e);
        });
    }

    function settleThenQuit(M, slot) {
        const step = (what) => { log.core.info("career quit: " + what); };
        quiet.hold("career quit");
        step("save " + slot + " written, waiting for it to stay unchanged for " + QUIET_SAVE_MS + " ms (cap " + QUIET_CAP_MS + " ms)");
        const idle = () => data.get(["Save"], "isBusy", false) !== true;
        return stable(() => slotPrint(slot) + savePrint(), QUIET_SAVE_MS, QUIET_CAP_MS, idle).then((r) => {
            step(r.ok ? "save settled after " + r.ms + " ms" : "save did not settle in " + r.ms + " ms, quitting anyway");
            step("draining the loopback queue");
            return drainLoopback();
        }).then((r) => {
            step(r.ok ? "loopback idle after " + r.ms + " ms" : "loopback still busy after " + r.ms + " ms (" + r.waiting + " waiting, " + r.active + " active), continuing");
            step("waiting for " + QUIET_HUB_MS + " ms without hub model changes");
            return stable(() => hubPrint(slot), QUIET_HUB_MS, QUIET_CAP_MS);
        }).then((r) => {
            step(r.ok ? "hub quiet after " + r.ms + " ms" : "hub never went quiet in " + r.ms + " ms, quitting anyway");
        }).catch((e) => {
            log.core.warn("career quit: the settle failed, quitting anyway", e);
        }).then(() => quitAfterDay(M, step, QUIT_ROUNDS));
    }

    const QUIT_ROUNDS = 3;

    function quitAfterDay(M, step, rounds) {
        let capped = false;
        return dayDone(M, step).then((r) => {
            capped = !r.ok;
        }, (e) => {
            log.core.warn("career quit: the day check failed, quitting anyway", e);
        }).then(() => {
            step("sending QuitGame from a fresh timer in " + QUIT_DELAY_MS + " ms");
            return log.flush ? log.flush() : null;
        }).then(() => new Promise((resolve) => setTimeout(() => {
            if (rounds > 1 && !capped && hudAdvancing()) {
                step("days started advancing again before QuitGame went out");
                resolve(quitAfterDay(M, step, rounds - 1));
                return;
            }
            releaseAtMenu(M, "career quit");
            try {
                sendRaw(M, "QuitGame");
            }
            catch (e) {
                log.core.error("career quit: QuitGame threw", e);
                uncover();
                quiet.release("career quit");
            }
            resolve();
        }, QUIT_DELAY_MS)));
    }

    function resumeCreated(opts) {
        const o = opts || {};
        if (!bridge) {
            finishCreated({ slot: null });
            return Promise.resolve(null);
        }
        hubReached = true;
        endCreateWait();
        if (ui && ui.overlay)
            ui.overlay(null);
        return pendingAnswer().then((p) => {
            if (p && (p.stage === BORN_LOAD || p.stage === BORN_LOADED))
                return finishSeasoned(p);
            if (p && (p.stage === BORN_QUIT || p.stage === BORN_START))
                return seasonMissed(p);
            if (!p || p.stage !== "created") {
                finishCreated({ slot: null });
                return null;
            }
            const type = p.career && p.career !== "stock" ? find(p.career) : null;
            const team = typeof p.team === "number" ? p.team : null;
            log.core.info("career created: " + (type ? type.id : "stock") + ", saving once the hub is live");
            if (type && cover)
                cover.show(type.year, "Saving the new career first");
            const since = Math.floor(Date.now() / 1000);
            return modules().then((M) => waitHubLive(team).then((live) => {
                if (!live)
                    log.core.warn("career created: the hub never reported the team, saving anyway");
                return pause(HUB_SETTLE_MS);
            }).then(() => saveFresh(M, since)).then((slot) => {
                if (!slot) {
                    log.core.error("career created: no new save appeared");
                    uncover();
                    const failure = new Error("Couldn't find the saved career after " + SAVE_TRIES + " tries. Your saves are untouched, try again.");
                    finishCreated(null, failure);
                    return pendingPut(null).then(() => { throw failure; });
                }
                if (!type) {
                    finishCreated({ slot, career: "stock", seasoned: true });
                    return pendingPut(null).then(() => ({ slot }));
                }
                return pendingPut({ career: type.id, team, slot, stage: BORN_QUIT, since }).then(() => {
                    finishCreated({ slot, career: type.id, seasoned: false });
                    settleThenQuit(M, slot);
                    return { slot };
                });
            }));
        }).catch((e) => {
            log.core.error("career created flow failed", e);
            uncover();
            if (!createdResult && !createdFailure)
                finishCreated(null, e instanceof Error ? e : new Error(String(e)));
            return null;
        });
    }

    let lastFailure = null;

    function applyAndCheck(type, flow, started) {
        return Promise.resolve(started).then((reply) => {
            const slot = reply && typeof reply.slot === "string" && reply.slot ? reply.slot : null;
            if (!slot)
                throw notApplied("the launcher did not say which save it built the season in");
            return ask("/of?slot=" + encodeURIComponent(slot)).then((of) => {
                if (!of)
                    throw notApplied("the launcher could not read save " + slot + " back");
                const found = of.career === type.id || of.career === type.key;
                if (!found || Number(of.year) !== Number(type.year))
                    throw notApplied("save " + slot + " is " + (found ? "the " + of.year + " season" : of.career === "stock" ? "a stock career" : "another career") + ", not the " + type.year + " season");
                flow.slot = slot;
                return reply;
            });
        });
    }

    function notApplied(why, title) {
        const e = new Error(why);
        e.notApplied = title || "The season could not be applied to this career";
        return e;
    }

    function startFailed(type, o, flow, e) {
        lastFailure = { type, team: o.team === undefined ? null : o.team, slot: typeof o.slot === "string" ? o.slot : null, since: typeof o.since === "number" ? o.since : undefined };
        const older = e && e.code === "slot_older_than_request";
        ui.notice({
            year: type.year,
            slot: typeof o.slot === "string" ? o.slot : null,
            title: older ? "The season could not be applied to this career" : e && e.notApplied ? e.notApplied : null,
            reason: older ? "The saved career" + (e.slot ? " (" + e.slot + ")" : "") + " looks older than the one just created, so nothing was changed." : String((e && e.message) || e).replace(/\.?$/, "."),
        });
    }

    function runStart(type, opts) {
        const o = opts || {};
        const show = o.show !== false;
        const flow = { slot: o.slot === undefined ? null : o.slot };
        const stages = o.born ? BORN_STEPS : STEPS;
        const again = o.born && o.why ? String(o.why) : null;
        const steps = [
            ["Returning to the main menu", (M) => Promise.resolve(calls.quitToMenu ? calls.quitToMenu(type) : quitToMenu(M)).then(() => settleBeforeStart(flow.slot))],
            ["Building the " + type.year + " season", () => {
                if (!flow.slot)
                    return Promise.reject(notApplied("the saved career could not be found; your saves are untouched, try again", "Couldn't find the saved career"));
                return applyAndCheck(type, flow, calls.start ? calls.start(type) : start(flow.slot, type, o.since));
            }],
            ["Loading your career", (M) => {
                if (!flow.slot)
                    throw new Error("no save is named for the season career, so none is loaded");
                set(type.id, true);
                return applyLooks(type).then(() => {
                    loadSent = Date.now();
                    sendRaw(M, "LoadGame", flow.slot);
                });
            }],
        ];
        const first = o.from || 0;
        let failedAt = -1;
        flowing = true;
        stopWaiting();
        loadSent = 0;
        hubReached = false;
        endCreateWait();
        set(type.id, true);
        overlay(show, { year: type.year, step: steps[first][0], error: null });
        let chain = modules();
        steps.forEach((s, i) => {
            if (i < first)
                return;
            chain = chain.then((M) => {
                overlay(show, { step: s[0] });
                log.core.info("career start: " + s[0]);
                return pendingPut({ career: type.id, team: o.team === undefined ? null : o.team, slot: flow.slot, stage: stages[i], since: typeof o.since === "number" ? o.since : null, why: again }).then(() => s[1](M)).then(() => M, (e) => {
                    failedAt = i;
                    throw e;
                });
            });
        });
        return chain.then(() => {
            set(type.id, false);
            flowing = false;
            lastFailure = null;
            overlay(show, null);
            if (o.born)
                return pendingPut({ career: type.id, team: o.team === undefined ? null : o.team, slot: flow.slot, stage: BORN_LOADED }).then(() => ({ slot: flow.slot }));
            return pendingPut(null).then(() => ({ slot: flow.slot }));
        }, (e) => {
            log.core.error("career start failed", e);
            flowing = false;
            loadSent = 0;
            if (failedAt === 1 && show && !o.born && ui && ui.notice) {
                overlay(show, null);
                log.core.warn("career start: /start failed, the stage stays saved and the player is offered retry, resume or removing the stock save");
                startFailed(type, o, flow, e);
                throw e;
            }
            overlay(show, { error: String((e && e.message) || e) });
            if (o.born)
                return bornFailed(type, o.team, flow.slot, String((e && e.message) || e)).then(() => { throw e; });
            return pendingPut(null).then(() => { throw e; });
        });
    }

    let bornEnds = [];

    function bornFailed(type, team, slot, why) {
        return pendingPut({ career: type.id, team: team === undefined ? null : team, slot, stage: BORN_FAILED, why }).then((kept) => {
            const waiters = bornEnds;
            bornEnds = [];
            for (const w of waiters)
                w({ state: "failed", why });
            return kept;
        });
    }

    function retryStart() {
        if (!lastFailure)
            return Promise.reject(new Error("no failed start to retry"));
        const f = lastFailure;
        if (ui && ui.notice)
            ui.notice(null);
        return runStart(f.type, { team: f.team === null ? undefined : f.team, slot: f.slot, since: f.since, from: 1 });
    }

    function resumeStage() {
        return pendingGet().then((p) => {
            const type = p && p.career ? find(p.career) : null;
            if (!type || type.stock || !p.stage)
                throw new Error("no saved stage to resume");
            if (ui && ui.notice)
                ui.notice(null);
            return runStart(type, { team: typeof p.team === "number" ? p.team : undefined, slot: typeof p.slot === "string" ? p.slot : null, since: typeof p.since === "number" ? p.since : undefined, from: p.stage === "load" ? 2 : 1 });
        });
    }

    function abandonStart() {
        lastFailure = null;
        if (flowing)
            return Promise.resolve(null);
        if (ui && ui.notice)
            ui.notice(null);
        reset();
        restoreLooks();
        return pendingPut(null);
    }

    function discardStock() {
        if (!bridge)
            return Promise.reject(new Error("the launcher's career bridge is not available"));
        const slot = lastFailure && typeof lastFailure.slot === "string" ? lastFailure.slot : null;
        return http.request("POST", bridge + "/discard", JSON.stringify({ slot }), LOOKUP_TIMEOUT_MS).then((reply) => {
            if (reply.status !== 200)
                throw http.failure(reply);
            log.core.info("career start: removed the stock save " + reply.json.slot + " after a backup at " + reply.json.backup);
            lastFailure = null;
            set("stock", false);
            return pendingPut(null).then(() => reply.json);
        });
    }

    function newCareer(opts) {
        const o = opts || {};
        const type = o.type ? (typeof o.type === "string" ? find(o.type) : o.type) : null;
        if (o.type && !type)
            return Promise.reject(new Error("unknown career type " + o.type));
        if (flowing)
            return Promise.reject(new Error("a career is already being started"));
        dropLoad(true);
        opensCareer();
        hubReached = false;
        endCreateWait();
        const season = type && !type.stock ? type : null;
        const show = o.show !== false;
        return modules().then((M) => {
            const team = Number(o.team);
            if (!(team >= 1))
                throw new Error("newCareer needs the stock TeamID of the team to play");
            if (!season && stuck) {
                log.core.error("a stock career was blocked: career.looks.restore failed");
                if (show && ui && ui.blocked)
                    ui.blocked(STUCK_TITLE, STUCK_MESSAGE);
                throw new Error(STUCK_MESSAGE);
            }
            if (season)
                set(season.id, true);
            if (show && season)
                overlay(true, { year: season.year, step: "Creating your career", error: null });
            return beginCreate(season, team).then(() => {
                sendRaw(M, "SkipCinematics");
                sendRaw(M, "ChangeTeam", team);
                applySettings(M, o.settings);
                sendRaw(M, "NewCareer");
                return new Promise((resolve, reject) => {
                    createTimer = setTimeout(() => {
                        createTimer = null;
                        if (hubReached || createdResult || createdFailure)
                            return;
                        flowing = false;
                        overlay(show, { error: "The game did not switch to the new career." });
                        reject(new Error("the frontend view did not switch to the career hub within " + CREATE_WAIT_MS / 1000 + " s"));
                    }, CREATE_WAIT_MS);
                });
            });
        });
    }

    let loads = 0;

    // `opts.wanted` is asked right before the game is told to load: one that got ready after its caller gave it up is not sent.
    function load(slot, opts) {
        if (waitsForCars)
            return loadWithCars(slot, opts);
        const wanted = opts && typeof opts.wanted === "function" ? opts.wanted : () => true;
        const mine = ++loads;
        const given = () => new Error("the load was given up before the game got ready for it");
        const show = !opts || opts.show !== false;
        const named = slot === undefined || slot === null ? null : String(slot);
        return startClear(named === null ? "ContinueGame" : "LoadGame " + named).then((clear) => {
            if (!clear)
                throw new Error("the season is still being put into the new career");
            if (!wanted())
                throw given();
            opensCareer();
            return modules();
        }).then((M) => {
            if (!wanted()) {
                if (mine === loads)
                    opening = false;
                throw given();
            }
            quiet.hold("career load", LOAD_QUIET_MS);
            const wait = new Promise((resolve) => setTimeout(() => resolve(true), LOAD_WAIT_MS));
            return Promise.race([forgetCreated().then(() => prepareLoad(named)), wait]).then((ok) => {
                if (ok === false) {
                    log.core.error("a stock career was blocked: career.looks.restore failed");
                    if (show && ui && ui.blocked)
                        ui.blocked(STUCK_TITLE, STUCK_MESSAGE);
                    throw new Error(STUCK_MESSAGE);
                }
                if (!wanted())
                    throw given();
                const go = () => sendRaw(M, named === null ? "ContinueGame" : "LoadGame", named === null ? undefined : named);
                const wrong = lookMismatch(current.type);
                if (wrong)
                    log.core.warn("career: " + current.type.id + " loads with the cars of " + mountedLook + ", which Play mounted");
                if (wrong && show && ui && ui.blocked) {
                    quiet.release("career load");
                    ui.blocked(LOOK_TITLE, wrong, () => {
                        quiet.hold("career load", LOAD_QUIET_MS);
                        go();
                    });
                }
                else
                    go();
            }).catch((e) => {
                if (mine === loads) {
                    opening = false;
                    quiet.release("career load");
                }
                throw e;
            });
        });
    }

    function always() {
        return true;
    }

    // As load, while loads wait for their season cars.
    function loadWithCars(slot, opts) {
        const wanted = opts && typeof opts.wanted === "function" ? opts.wanted : always;
        const show = !opts || opts.show !== false;
        const named = slot === undefined || slot === null ? null : String(slot);
        const key = named === null ? "ContinueGame" : "LoadGame " + named;
        const last = loading;
        if (last && !last.dropped) {
            const waits = !last.sentAt && last.wanted();
            if (waits && last.key === key) {
                // The player wants the save a room asked for: it goes out even if the room gives it up.
                if (wanted === always)
                    last.wanted = always;
                return last.promise;
            }
            if (!show && last.key !== key && (waits || (last.sentAt && Date.now() - last.sentAt < LOAD_QUIET_MS)))
                return Promise.reject(notSent("Another career is opening. Go back to the main menu and open the room's career again."));
            if (!last.sentAt)
                dropLoad(true);
        }
        const mine = { key, show, wanted, sentAt: 0, dropped: false, stale: false, promise: null, giveUp: null };
        loading = mine;
        const given = new Promise((resolve, reject) => { mine.giveUp = reject; });
        mine.promise = Promise.race([given, openSave(mine, named)]).then((v) => {
            if (loading === mine && !mine.sentAt)
                loading = null;
            return v;
        }, (e) => {
            if (loading === mine)
                loading = null;
            throw e;
        });
        return mine.promise;
    }

    function openSave(mine, named) {
        const show = mine.show;
        const checked = () => {
            if (mine.dropped)
                throw notSent(mine.key + " was given up before it was sent");
            if (!mine.wanted())
                throw new Error("the load was given up before the game got ready for it");
        };
        const absent = !!nativeApi && nativeApi.state === "absent";
        const prepared = (tries) => {
            mine.stale = false;
            return Promise.race([forgetCreated().then(() => prepareLoad(named, () => mine.dropped)), loadWait(absent)])
                .then((ok) => (mine.stale && tries > 1 && !mine.dropped ? prepared(tries - 1) : ok));
        };
        let noticeTimer = 0;
        const notice = (on) => {
            clearTimeout(noticeTimer);
            if (!mine.dropped && show && ui && ui.opening)
                ui.opening(on);
        };
        return startClear(mine.key).then((clear) => {
            if (!clear)
                throw new Error("the season is still being put into the new career");
            checked();
            opensCareer();
            return modules();
        }).then((M) => {
            quiet.hold("career load", LOAD_TRIES * CARS_WAIT_MS + LOAD_QUIET_MS);
            noticeTimer = setTimeout(() => {
                if (!mine.dropped)
                    notice(true);
            }, LOAD_NOTICE_MS);
            return prepared(LOAD_TRIES).then((ok) => {
                notice(false);
                checked();
                if (ok === false) {
                    log.core.error("a stock career was blocked: career.looks.restore failed");
                    if (show && ui && ui.blocked)
                        ui.blocked(STUCK_TITLE, STUCK_MESSAGE);
                    throw new Error(STUCK_MESSAGE);
                }
                const go = () => {
                    if (mine.dropped)
                        return;
                    quiet.hold("career load", LOAD_QUIET_MS);
                    mine.sentAt = Date.now();
                    loading = mine;
                    sendRaw(M, named === null ? "ContinueGame" : "LoadGame", named === null ? undefined : named);
                };
                const wrong = lookMismatch(current.type);
                if (wrong)
                    log.core.warn("career: " + current.type.id + " loads with the cars of " + mountedLook + ", which Play mounted");
                if (wrong && show && ui && ui.blocked) {
                    quiet.release("career load");
                    ui.blocked(LOOK_TITLE, wrong, go);
                }
                else {
                    go();
                }
            }).catch((e) => {
                notice(false);
                if (loading === mine || !loading) {
                    opening = false;
                    quiet.release("career load");
                }
                throw e;
            });
        });
    }

    function blocksStock() {
        return !current.pending && stuck;
    }

    function api(native) {
        const view = {
            get id() { return current.type.id; },
            get addon() { return current.type.addon; },
            get key() { return current.type.key; },
            get name() { return current.type.name; },
            get year() { return current.type.year; },
            get stock() { return !!current.type.stock; },
            get pending() { return current.pending; },
            newCareer,
            loadGame: load,
            created,
            seasonFlow,
            get types() { return list().map((t) => ({ id: t.id, addon: t.addon, key: t.key, name: t.name, year: t.year, stock: !!t.stock })); },
        };
        const out = {};
        const configurable = (descriptors) => {
            for (const key of Object.keys(descriptors))
                descriptors[key].configurable = true;
            return descriptors;
        };
        if (native)
            Object.defineProperties(out, configurable(Object.getOwnPropertyDescriptors(native)));
        Object.defineProperties(out, configurable(Object.getOwnPropertyDescriptors(view)));
        return Object.freeze(out);
    }

    exports.STOCK = STOCK;
    exports.setup = setup;
    exports.list = list;
    exports.find = find;
    exports.hasTypes = hasTypes;
    exports.snapshot = snapshot;
    exports.set = set;
    exports.reset = reset;
    exports.holds = holds;
    exports.usesCareer = usesCareer;
    exports.resolveLoaded = resolveLoaded;
    exports.start = start;
    exports.api = api;
    exports.registerUi = registerUi;
    exports.setCalls = setCalls;
    exports.isFlowing = isFlowing;
    exports.isBypassing = isBypassing;
    exports.waitingStart = waitingStart;
    exports.stopWaiting = stopWaiting;
    exports.dropStart = dropStart;
    exports.opensCareer = opensCareer;
    exports.isOpening = isOpening;
    exports.START_STAGES = START_STAGES;
    exports.startState = startState;
    exports.startClear = startClear;
    exports.bornFailed = bornFailed;
    exports.runStart = runStart;
    exports.retryStart = retryStart;
    exports.resumeStage = resumeStage;
    exports.discardStock = discardStock;
    exports.abandonStart = abandonStart;
    exports.beginCreate = beginCreate;
    exports.resumeCreated = resumeCreated;
    exports.registerCover = registerCover;
    exports.forgetCreated = forgetCreated;
    exports.settleThenQuit = settleThenQuit;
    exports.settleBeforeStart = settleBeforeStart;
    exports.created = created;
    exports.seasonFlow = seasonFlow;
    exports.BORN = Object.freeze({ QUIT: BORN_QUIT, START: BORN_START, LOAD: BORN_LOAD, LOADED: BORN_LOADED, FAILED: BORN_FAILED });
    exports.newCareer = newCareer;
    exports.load = load;
    exports.slotNames = slotNames;
    exports.teamShort = teamShort;
    exports.teamLogo = teamLogo;
    exports.blocksStock = blocksStock;
    exports.lookMismatch = lookMismatch;
    exports.LOOK_TITLE = LOOK_TITLE;
    exports.STUCK_TITLE = STUCK_TITLE;
    exports.STUCK_MESSAGE = STUCK_MESSAGE;
    exports.lookup = lookup;
    exports.movedStaff = () => (loadedMarker ? loadedMarker.moved : null);
    exports.progressive = () => (loadedMarker && loadedMarker.progressive ? Object.assign({ year: loadedMarker.year }, loadedMarker.progressive) : null);
    exports.cached = cached;
    exports.forget = forget;
    exports.pendingGet = pendingGet;
    exports.pendingPut = pendingPut;
    exports.setNative = setNative;
    exports.applyLooks = applyLooks;
    exports.dropLoad = dropLoad;
    exports.waitForCars = (on) => { waitsForCars = !!on; };
    exports.restoreLooks = restoreLooks;
    exports.looksStuck = looksStuck;
    exports.prepareLoad = prepareLoad;
    exports.hasBridge = () => !!bridge;
    exports.current = () => current.type;
    exports.isPending = () => current.pending;
});
