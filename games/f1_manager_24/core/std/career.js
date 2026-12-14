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

    function set(id, pending) {
        const type = find(id) || STOCK;
        const next = { type, pending: !!pending && !type.stock };
        if (next.type === current.type && next.pending === current.pending)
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
        return wanted.some((entry) => matches(entry, addon, type));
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

    function resolveLoaded(slot) {
        if (!hasTypes())
            return Promise.resolve();
        const started = generation;
        const path = slot === undefined || slot === null ? "/of" : "/of?slot=" + encodeURIComponent(String(slot));
        return ask(path).then((answer) => {
            if (started !== generation && current.pending)
                return;
            const id = answer && typeof answer.career === "string" ? answer.career : "stock";
            set(find(id) ? id : "stock", false);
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
            const info = answer ? { career: String(answer.career || "stock"), year: Number(answer.year) || 0, day: Number(answer.day) || 0, stock: !answer.career || answer.career === "stock" } : null;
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

    function start(slot, type) {
        if (!bridge)
            return Promise.reject(new Error("the launcher's career bridge is not available"));
        return http.request("POST", bridge + "/start", JSON.stringify({ career: (type || current.type).id, slot: slot === undefined ? null : slot }), 60000).then((reply) => {
            if (reply.status !== 200)
                throw http.failure(reply);
            return reply.json;
        });
    }

    function pendingGet() {
        return ask("/pending").then((p) => (p && typeof p === "object" ? p : null));
    }

    function pendingPut(state) {
        if (!bridge)
            return Promise.resolve(null);
        const body = JSON.stringify(Object.assign({ career: null, team: null, slot: null, stage: null }, state || {}));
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

    function applyLooks(type) {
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
            return nativeBounded("set", { set: String(mine[0].data.set || type.key), writes }).then((reply) => {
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

    function prepareLoad(slot) {
        if (!hasTypes())
            return Promise.resolve(true);
        const wait = current.pending ? Promise.resolve() : resolveLoaded(slot);
        return wait.then(() => (current.type.stock ? restoreLooks() : applyLooks(current.type))).then(() => !(current.type.stock && stuck));
    }


    const SAVE_SETTLE_MS = 2000;
    const SLOT_WAIT_MS = 6000;
    const MENU_WAIT_MS = 20000;
    const LOAD_WAIT_MS = 5000;
    const STUCK_TITLE = "Season cars";
    const STUCK_MESSAGE = "Season cars couldn't be switched back. Restart the game to play a stock career.";
    const DIFFICULTY = { veryeasy: 0, easy: 1, medium: 2, hard: 3, veryhard: 4 };
    const STEPS = ["quit", "start", "load"];

    let ui = null;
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

    function isFlowing() {
        return flowing;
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

    function slotKeys() {
        const out = {};
        const keys = new Set(data.children(["Save", "Saves"], { prop: "slotName", limit: 64 }));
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

    function waitFreshSlot(before) {
        const until = Date.now() + SLOT_WAIT_MS;
        const look = () => {
            const now = slotKeys();
            const fresh = Object.keys(now).filter((n) => !(n in before));
            if (fresh.length)
                return Promise.resolve(fresh[0]);
            const changed = Object.keys(now).filter((n) => JSON.stringify(now[n]) !== JSON.stringify(before[n]));
            if (changed.length)
                return Promise.resolve(changed[0]);
            if (Date.now() > until)
                return Promise.resolve(null);
            return pause(250).then(look);
        };
        return look();
    }

    function quitToMenu(M) {
        if (!M.Nav || !M.Screens) {
            sendRaw(M, "QuitGame");
            return Promise.resolve();
        }
        return new Promise((resolve, reject) => {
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

    function overlay(show, state) {
        if (show && ui && ui.overlay)
            ui.overlay(state);
    }

    const CREATE_WAIT_MS = 120000;
    const HUB_WAIT_MS = 90000;
    const HUB_SETTLE_MS = 2500;
    const SAVE_TRIES = 4;
    let createdResult = null;
    let createdFailure = null;
    let createdWaiters = [];

    function beginCreate(type, team) {
        const id = type && !type.stock ? type.id : "stock";
        if (!bridge)
            return Promise.reject(new Error("the launcher's career bridge is not available, so the new career could not be tracked across the view switch"));
        const body = JSON.stringify({ career: id, team: team === undefined || team === null ? null : Number(team), slot: null, stage: "created" });
        return http.request("POST", bridge + "/pending", body, LOOKUP_TIMEOUT_MS).then((reply) => {
            if (reply.status !== 200)
                throw new Error("the launcher's career bridge refused the new career (" + reply.status + ")");
            return reply.json;
        }, (err) => {
            throw new Error("the launcher's career bridge did not answer: " + (err && err.message));
        });
    }

    function created() {
        if (createdFailure)
            return Promise.reject(createdFailure);
        if (createdResult)
            return Promise.resolve(createdResult);
        return new Promise((resolve, reject) => createdWaiters.push({ resolve, reject }));
    }

    function finishCreated(result, failure) {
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

    function saveFresh(M) {
        const attempt = (n) => {
            const before = slotKeys();
            sendRaw(M, "NewSave");
            return pause(SAVE_SETTLE_MS).then(() => waitFreshSlot(before)).then((slot) => {
                if (slot || n >= SAVE_TRIES)
                    return slot;
                log.core.warn("career created: NewSave made no slot, trying again");
                return attempt(n + 1);
            });
        };
        return attempt(1);
    }

    const QUIET_SAVE_MS = 3000;
    const QUIET_HUB_MS = 2000;
    const QUIET_CAP_MS = 30000;
    const DRAIN_CAP_MS = 5000;
    const QUIET_TICK_MS = 250;
    const QUIT_DELAY_MS = 400;

    function slotPrint(slot) {
        const v = data.getMany(["Save", "Saves", slot], ["modificationTime", "dataSize"]);
        return JSON.stringify([v.modificationTime === undefined ? null : v.modificationTime, v.dataSize === undefined ? null : v.dataSize]);
    }

    function savePrint() {
        const v = data.getMany(["Save"], ["savingState", "isBusy"]);
        return JSON.stringify([v.savingState === undefined ? null : v.savingState, v.isBusy === undefined ? null : v.isBusy]);
    }

    function hubPrint(slot) {
        return JSON.stringify([savePrint(), slotPrint(slot), data.get(["Teams"], "playerTeamID", 0)]);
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
        }).then(() => {
            step("sending QuitGame from a fresh timer in " + QUIT_DELAY_MS + " ms");
            return log.flush ? log.flush() : null;
        }).then(() => new Promise((resolve) => setTimeout(() => {
            releaseAtMenu(M, "career quit");
            try {
                sendRaw(M, "QuitGame");
            }
            catch (e) {
                log.core.error("career quit: QuitGame threw", e);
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
        return pendingGet().then((p) => {
            if (!p || p.stage !== "created") {
                finishCreated({ slot: null });
                return null;
            }
            const type = p.career && p.career !== "stock" ? find(p.career) : null;
            const team = typeof p.team === "number" ? p.team : null;
            log.core.info("career created: " + (type ? type.id : "stock") + ", saving once the hub is live");
            return modules().then((M) => waitHubLive(team).then((live) => {
                if (!live)
                    log.core.warn("career created: the hub never reported the team, saving anyway");
                return pause(HUB_SETTLE_MS);
            }).then(() => saveFresh(M)).then((slot) => {
                if (!slot) {
                    log.core.error("career created: no new save appeared");
                    const failure = new Error("the new career was created but no save appeared after " + SAVE_TRIES + " tries");
                    finishCreated(null, failure);
                    return pendingPut(null).then(() => { throw failure; });
                }
                if (!type) {
                    finishCreated({ slot });
                    return pendingPut(null).then(() => ({ slot }));
                }
                return pendingPut({ career: type.id, team, slot, stage: "quit" }).then(() => {
                    finishCreated({ slot });
                    settleThenQuit(M, slot);
                    return { slot };
                });
            }));
        }).catch((e) => {
            log.core.error("career created flow failed", e);
            if (!createdResult && !createdFailure)
                finishCreated(null, e instanceof Error ? e : new Error(String(e)));
            return null;
        });
    }

    function runStart(type, opts) {
        const o = opts || {};
        const show = o.show !== false;
        const flow = { slot: o.slot === undefined ? null : o.slot };
        const steps = [
            ["Returning to the main menu", (M) => (calls.quitToMenu ? calls.quitToMenu(type) : quitToMenu(M))],
            ["Building the " + type.year + " season", () => (calls.start ? calls.start(type) : start(flow.slot, type))],
            ["Loading your career", (M) => {
                set(type.id, true);
                return applyLooks(type).then(() => sendRaw(M, flow.slot ? "LoadGame" : "ContinueGame", flow.slot || undefined));
            }],
        ];
        const first = o.from || 0;
        flowing = true;
        set(type.id, true);
        overlay(show, { year: type.year, step: steps[first][0], error: null });
        let chain = modules();
        steps.forEach((s, i) => {
            if (i < first)
                return;
            chain = chain.then((M) => {
                overlay(show, { step: s[0] });
                log.core.info("career start: " + s[0]);
                return pendingPut({ career: type.id, team: o.team === undefined ? null : o.team, slot: flow.slot, stage: STEPS[i] }).then(() => s[1](M)).then(() => M);
            });
        });
        return chain.then(() => {
            set(type.id, false);
            flowing = false;
            overlay(show, null);
            return pendingPut(null).then(() => ({ slot: flow.slot }));
        }, (e) => {
            log.core.error("career start failed", e);
            flowing = false;
            overlay(show, { error: String((e && e.message) || e) });
            return pendingPut(null).then(() => { throw e; });
        });
    }

    function newCareer(opts) {
        const o = opts || {};
        const type = o.type ? (typeof o.type === "string" ? find(o.type) : o.type) : null;
        if (o.type && !type)
            return Promise.reject(new Error("unknown career type " + o.type));
        if (flowing)
            return Promise.reject(new Error("a career is already being started"));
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
                    setTimeout(() => {
                        flowing = false;
                        overlay(show, { error: "The game did not switch to the new career." });
                        reject(new Error("the frontend view did not switch to the career hub within " + CREATE_WAIT_MS / 1000 + " s"));
                    }, CREATE_WAIT_MS);
                });
            });
        });
    }

    function load(slot, opts) {
        const show = !opts || opts.show !== false;
        const named = slot === undefined || slot === null ? null : String(slot);
        return modules().then((M) => {
            const wait = new Promise((resolve) => setTimeout(() => resolve(true), LOAD_WAIT_MS));
            return Promise.race([prepareLoad(named), wait]).then((ok) => {
                if (ok === false) {
                    log.core.error("a stock career was blocked: career.looks.restore failed");
                    if (show && ui && ui.blocked)
                        ui.blocked(STUCK_TITLE, STUCK_MESSAGE);
                    throw new Error(STUCK_MESSAGE);
                }
                sendRaw(M, named === null ? "ContinueGame" : "LoadGame", named === null ? undefined : named);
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
    exports.runStart = runStart;
    exports.beginCreate = beginCreate;
    exports.resumeCreated = resumeCreated;
    exports.settleThenQuit = settleThenQuit;
    exports.created = created;
    exports.newCareer = newCareer;
    exports.load = load;
    exports.slotNames = slotNames;
    exports.teamShort = teamShort;
    exports.teamLogo = teamLogo;
    exports.blocksStock = blocksStock;
    exports.STUCK_TITLE = STUCK_TITLE;
    exports.STUCK_MESSAGE = STUCK_MESSAGE;
    exports.lookup = lookup;
    exports.cached = cached;
    exports.forget = forget;
    exports.pendingGet = pendingGet;
    exports.pendingPut = pendingPut;
    exports.setNative = setNative;
    exports.applyLooks = applyLooks;
    exports.restoreLooks = restoreLooks;
    exports.looksStuck = looksStuck;
    exports.prepareLoad = prepareLoad;
    exports.hasBridge = () => !!bridge;
    exports.current = () => current.type;
    exports.isPending = () => current.pending;
});
