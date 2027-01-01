// Swofty Core: the loader behind Swofty Std for F1 Manager 2024. Every Gameface view loads it through the pak's
// js/config/RequireConfig.js. It reads swofty/registry.json, applies the runtime registries (strings, images, colours, fonts,
// ui elements, menu pages and entries), loads each addon's entry module and hands it its std object.
define(["require", "exports", "./lib/log", "./lib/quiet", "./lib/game", "./lib/data", "./lib/events", "./lib/style", "./lib/screens", "./lib/slots", "./lib/menu", "./lib/entry", "./lib/guard", "./lib/bridge", "./lib/http", "./lib/home", "./std/native", "./std/wrappers", "./std/race", "./std/strings", "./std/images", "./std/colours", "./std/fonts", "./std/elements", "./std/tracks", "./std/career", "./std/progressive", "./std/waiting", "./std/unloaded", "./std/left", "./std/building", "./lib/picker", "./lib/options", "./lib/stop", "./std/gate", "./lib/continue"], function (require, exports, log, quiet, game, data, events, style, screens, slots, menu, entry, guard, bridge, http, home, native, wrappers, race, strings, images, colours, fonts, elements, tracks, career, progressive, waiting, unloaded, left, building, picker, optionRows, stop, gate, continueLog) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    const VERSION = "0.3.1";
    const STD_VERSION = "1.2.0";
    const POLL_MS = 250;
    const OPTIONS_SYNC_MS = 1000;
    const ADDON_TIMEOUT_MS = 15000;
    const ENGINE_TIMEOUT_MS = 60000;
    const RENDER_TIMEOUT_MS = 120000;
    const LOOPBACK_FIRST_REPORT_MS = 60000;
    const LOOPBACK_REPORT_MS = 600000;
    const EARLY_MODULES = {
        preact: "common/lib/preact",
        Engine: "common/core/Engine",
        Localisation: "common/core/Localisation",
        System: "common/core/System",
        TrackUtil: "project/utils/TrackUtil",
        TeamLogoConfig: "project/utils/TeamLogoConfig",
        Color: "common/lib/color",
        CharacterImage: "project/components/CharacterImage",
    };
    const LATE_MODULES = {
        DataStore: "common/core/DataStore",
        DataStoreHelper: "common/util/DataStoreHelper",
        Input: "common/core/Input",
        InputTypes: "common/core/InputTypes",
        Focus: "common/core/Focus",
        GameTypes: "project/data/GameTypes",
    };
    // What only one of the game's views has: its navigation and the names of its screens.
    const VIEW_MODULES = {
        RaceWeekend: {
            RaceWeekendNavigation: "project/utils/RaceWeekendNavigation",
            RaceWeekendScreens: "project/data/RaceWeekendScreens",
        },
        TeamManagement: {
            TeamManagementNavigation: "project/utils/TeamManagementNavigation",
            TeamScreens: "project/data/TeamScreens",
        },
    };
    const RUNTIME_REGISTRIES = ["string", "image", "font", "colour", "ui.element", "menu.page", "menu.entry", "option", "track", "car.look", "race.rules"];
    const OPTIONS_STORE = "swofty.f1m.options";
    const TRACK_IDS = {
        albert_park: 1, bahrain: 2, shanghai: 3, baku: 4, barcelona: 5, monaco: 6, montreal: 7, paul_ricard: 8,
        red_bull_ring: 9, silverstone: 10, jeddah: 11, hungaroring: 12, spa_francorchamps: 13, monza: 14,
        marina_bay: 15, sochi: 16, suzuka: 17, hermanos_rodriguez: 18, circuit_of_the_americas: 19, interlagos: 20,
        yas_marina: 21, miami: 22, zandvoort: 23, imola: 24, vegas: 25, qatar: 26,
    };
    const CAS_MODULE = "project/utils/CASRaceCalendarUtils";
    const STAGE_MANAGER = "project/modules/raceWeekend/utils/StageManager";
    const CIRCUIT_CARD = "project/modules/cars/CarsPerformanceCircuitSelector";
    const EARLY_HOLD_MS = 2000;

    const bus = events.bus;
    const status = { core: VERSION, std: STD_VERSION, view: null, loaded: [], failed: [], booted: false };
    const addons = [];
    const owned = new Map();
    const stds = new Map();
    const entryModules = new Map();
    const liveTypes = new WeakMap();
    let registry = { schema: 1, addons: [], tracks: [], records: {} };
    let modules = {};
    let screen = null;
    let pollTimer = 0;
    let frameRequested = false;
    let earlyDone = null;
    const early = new Promise((resolve) => { earlyDone = resolve; });
    let lastFrame = 0;
    let slotsKnown = Promise.resolve();
    let appStarted = false;
    let redrawTimer = 0;
    let redrawWhy = "";

    function viewName() {
        try {
            const file = String(location.pathname || "").split(/[\\/]/).pop() || "";
            return file.replace(/\.html?$/i, "") || "unknown";
        }
        catch (e) {
            return "unknown";
        }
    }

    function absolute(url) {
        if (typeof url !== "string" || /^[a-z][a-z0-9+.-]*:/i.test(url))
            return url;
        let href = "";
        try {
            href = String(location.href).split("#")[0].split("?")[0];
        }
        catch (e) {
            return url;
        }
        const m = href.match(/^([a-z][a-z0-9+.-]*:\/\/[^/]*)(\/.*)?$/i);
        if (!m)
            return url;
        const dir = url.charAt(0) === "/" ? [] : (m[2] || "/").split("/").slice(1, -1);
        for (const part of url.split("/")) {
            if (part === "" || part === ".")
                continue;
            if (part === "..")
                dir.pop();
            else
                dir.push(part);
        }
        return m[1] + "/" + dir.join("/") + (/\/$/.test(url) ? "/" : "");
    }

    let base = null;

    function baseUrl() {
        if (base)
            return base;
        let rel = "swofty/";
        try {
            const url = require.toUrl("./registry.json");
            if (url)
                rel = url.replace(/registry\.json(\?.*)?$/, "");
        }
        catch (e) { }
        base = absolute(rel);
        return base;
    }

    function uiRoot() {
        return baseUrl().replace(/swofty\/$/, "");
    }

    function fileUrl(addonId, file) {
        if (typeof file !== "string" || !file || file.indexOf("..") >= 0)
            return null;
        if (/^[a-z][a-z0-9+.-]*:/i.test(file))
            return file;
        const p = file.replace(/\\/g, "/").replace(/^\/+/, "");
        if (/^swofty\//.test(p))
            return uiRoot() + p;
        return baseUrl() + "addons/" + addonId + "/" + p.replace(/^\.\//, "");
    }

    function own(owner, handle) {
        if (!handle)
            return handle;
        if (!owned.has(owner))
            owned.set(owner, []);
        owned.get(owner).push(handle);
        return handle;
    }

    function release(owner) {
        const handles = owned.get(owner) || [];
        owned.delete(owner);
        for (const handle of handles) {
            try {
                handle.remove();
            }
            catch (e) { }
        }
        bus.removeOwner(owner);
        bus.removeOwner(owner + "#when");
        slots.removeOwner(owner);
        style.removeOwner(owner);
        menu.removeOwner(owner);
        entry.removeOwner(owner);
        elements.removeOwner(owner);
    }

    function normalise(r) {
        if (!r || typeof r !== "object")
            r = {};
        r.addons = Array.isArray(r.addons) ? r.addons.filter((a) => a && typeof a.id === "string") : [];
        for (const a of r.addons)
            a.native = Array.isArray(a.native) ? a.native.filter((n) => typeof n === "string") : [];
        r.tracks = Array.isArray(r.tracks) ? r.tracks : [];
        const records = r.records && typeof r.records === "object" ? r.records : {};
        const out = {};
        for (const name of RUNTIME_REGISTRIES) {
            const list = Array.isArray(records[name]) ? records[name] : [];
            out[name] = list.filter((x) => x && typeof x.addon === "string" && typeof x.key === "string" && x.data && typeof x.data === "object");
        }
        if (!out.track.length && r.tracks.length) {
            out.track = r.tracks.filter((t) => t && typeof t.addon === "string").map((t) => ({ id: t.addon + "/" + (t.slot || t.name), addon: t.addon, key: String(t.slot || t.name || ""), data: t }));
        }
        r.records = out;
        r.off_tracks = Array.isArray(r.off_tracks) ? r.off_tracks : [];
        return r;
    }

    function loadRegistry() {
        const url = baseUrl() + "registry.json";
        return http.readText(url).then((text) => JSON.parse(text)).catch((error) => {
            log.core.warn("no registry at " + url + " (" + (error && error.message || error) + "): no addons are loaded");
            return null;
        }).then(normalise);
    }

    function entryModule(path) {
        if (typeof path !== "string" || !path)
            return null;
        let p = path.replace(/\\/g, "/").replace(/^\/+/, "");
        if (p.indexOf("..") >= 0)
            return null;
        p = p.replace(/^swofty\//, "").replace(/\.js$/i, "");
        return "./" + p;
    }

    function requireModule(id, timeoutMs) {
        return new Promise((resolve, reject) => {
            let done = false;
            const timer = setTimeout(() => { if (!done) { done = true; reject(new Error("timed out loading " + id)); } }, timeoutMs);
            try {
                require([id], (m) => { if (!done) { done = true; clearTimeout(timer); resolve(m); } }, (e) => { if (!done) { done = true; clearTimeout(timer); reject(e); } });
            }
            catch (e) {
                done = true;
                clearTimeout(timer);
                reject(e);
            }
        });
    }

    function timers(owner) {
        return {
            every(ms, callback) {
                const id = setInterval(() => {
                    try {
                        callback();
                    }
                    catch (e) {
                        log.scoped(owner).error("timer failed", e);
                    }
                }, Math.max(16, ms | 0));
                return own(owner, { remove() { clearInterval(id); } });
            },
            after(ms, callback) {
                const id = setTimeout(() => {
                    try {
                        callback();
                    }
                    catch (e) {
                        log.scoped(owner).error("timer failed", e);
                    }
                }, Math.max(0, ms | 0));
                return own(owner, { remove() { clearTimeout(id); } });
            },
        };
    }

    function engineApi(owner) {
        return {
            on(name, callback) {
                const Engine = modules.Engine;
                const wrapped = function () {
                    try {
                        return callback.apply(null, arguments);
                    }
                    catch (e) {
                        log.scoped(owner).error("engine listener " + name + " failed", e);
                    }
                };
                try {
                    if (Engine && Engine.addListener)
                        Engine.addListener(name, wrapped);
                    else if (window.engine && window.engine.on)
                        window.engine.on(name, wrapped);
                }
                catch (e) {
                    log.scoped(owner).error("cannot listen to " + name, e);
                }
                return own(owner, {
                    remove() {
                        try {
                            if (Engine && Engine.removeListener)
                                Engine.removeListener(name, wrapped);
                            else if (window.engine && window.engine.off)
                                window.engine.off(name, wrapped);
                        }
                        catch (e) { }
                    },
                });
            },
            send(name) {
                const Engine = modules.Engine;
                const args = Array.prototype.slice.call(arguments);
                try {
                    if (Engine && Engine.sendEvent)
                        return Engine.sendEvent.apply(Engine, args);
                    if (window.engine && window.engine.trigger)
                        return window.engine.trigger.apply(window.engine, args);
                }
                catch (e) {
                    log.scoped(owner).error("cannot send " + name, e);
                }
                return undefined;
            },
        };
    }

    function live(Component, owner, every) {
        const preact = modules.preact;
        if (!preact || typeof Component !== "function")
            return Component;
        const cache = liveTypes.get(Component) || {};
        const key = owner + "|" + (every || 0);
        if (cache[key])
            return cache[key];
        const Guarded = guard.guardType(preact, Component, owner);
        const ms = every && every > 0 ? Math.max(16, every | 0) : 0;
        const Live = class SwoftyLive extends preact.Component {
            componentDidMount() {
                const tick = () => {
                    if (quiet.gate("live views"))
                        return;
                    this.tick = (this.tick || 0) + 1;
                    this.forceUpdate();
                };
                if (ms)
                    this.timer = setInterval(tick, ms);
                else
                    this.sub = bus.on("poll", tick, owner);
            }
            componentWillUnmount() {
                clearInterval(this.timer);
                if (this.sub)
                    this.sub.remove();
            }
            render(props) {
                return preact.h(Guarded, Object.assign({}, props, { tick: this.tick || 0 }));
            }
        };
        cache[key] = Live;
        liveTypes.set(Component, cache);
        return Live;
    }

    function pageId(owner, page) {
        const p = String(page || "");
        if (!p || p === "swofty")
            return null;
        if (p.indexOf("/") > 0)
            return p.replace("/", ":");
        if (p.indexOf(":") > 0 || owner === "core")
            return p;
        return owner + ":" + p;
    }

    const optionValues = new Map();
    let bridgeOptions = null;
    let storeText = null;
    let storeCheckedAt = 0;

    function readStoreText() {
        try {
            return window.localStorage.getItem(OPTIONS_STORE) || "";
        }
        catch (e) {
            return storeText || "";
        }
    }

    function parseStore(text) {
        try {
            const v = JSON.parse(text || "{}");
            return v && typeof v === "object" ? v : {};
        }
        catch (e) {
            return {};
        }
    }

    function readStore() {
        storeText = readStoreText();
        return parseStore(storeText);
    }

    function writeStore(store) {
        storeText = JSON.stringify(store);
        try {
            window.localStorage.setItem(OPTIONS_STORE, storeText);
        }
        catch (e) { }
    }

    function storedValues(id, store) {
        const base = launcherOptions(id);
        const values = Object.assign({}, base);
        const changed = store[id] || {};
        for (const key of Object.keys(changed)) {
            const c = changed[key];
            if (c && Object.prototype.hasOwnProperty.call(base, key) && JSON.stringify(base[key]) === JSON.stringify(c.base))
                values[key] = c.value;
        }
        return values;
    }

    function syncOptions(force) {
        if (bridge.connected())
            return 0;
        const now = Date.now();
        if (!force && now - storeCheckedAt < OPTIONS_SYNC_MS)
            return 0;
        storeCheckedAt = now;
        const text = readStoreText();
        if (text === storeText)
            return 0;
        storeText = text;
        const store = parseStore(text);
        const changes = [];
        optionValues.forEach((values, id) => {
            const fresh = storedValues(id, store);
            for (const key of new Set(Object.keys(values).concat(Object.keys(fresh)))) {
                if (JSON.stringify(values[key]) === JSON.stringify(fresh[key]))
                    continue;
                if (Object.prototype.hasOwnProperty.call(fresh, key))
                    values[key] = fresh[key];
                else
                    delete values[key];
                changes.push({ addon: id, key, value: values[key] });
            }
        });
        for (const c of changes)
            bus.emit("option", c);
        if (changes.length)
            menu.refresh();
        return changes.length;
    }

    function launcherOptions(id) {
        const a = registry.addons.find((x) => x.id === id);
        return a && a.options || {};
    }

    function optionsOf(id) {
        if (!optionValues.has(id)) {
            syncOptions(true);
            const values = storedValues(id, parseStore(storeText));
            if (bridgeOptions && bridgeOptions[id] && typeof bridgeOptions[id] === "object")
                Object.assign(values, bridgeOptions[id]);
            optionValues.set(id, values);
        }
        return optionValues.get(id);
    }

    function setOption(id, key, value) {
        syncOptions(true);
        const values = optionsOf(id);
        if (values[key] === value)
            return;
        values[key] = value;
        const store = readStore();
        const mine = store[id] || {};
        const base = launcherOptions(id)[key];
        if (JSON.stringify(base) === JSON.stringify(value))
            delete mine[key];
        else
            mine[key] = { value, base: base === undefined ? null : base };
        store[id] = mine;
        writeStore(store);
        bridge.set(id, key, value);
        bus.emit("option", { addon: id, key, value });
        menu.refresh();
    }

    function applyBridge(options) {
        bridgeOptions = options;
        const changes = [];
        optionValues.forEach((values, id) => {
            const remote = options[id];
            if (!remote || typeof remote !== "object")
                return;
            for (const key of Object.keys(remote)) {
                if (JSON.stringify(values[key]) === JSON.stringify(remote[key]))
                    continue;
                values[key] = remote[key];
                changes.push({ addon: id, key, value: remote[key] });
            }
        });
        for (const c of changes)
            bus.emit("option", c);
        if (changes.length)
            menu.refresh();
    }

    function startBridge() {
        const address = registry.bridge && registry.bridge.options;
        if (!address)
            return;
        const started = bridge.start(address, {
            state: (options) => {
                try {
                    applyBridge(options);
                }
                catch (e) {
                    log.core.error("applying the launcher's option values failed", e);
                }
            },
            refused: (addon, key, err) => {
                log.scoped(addon).warn("the change to " + key + " did not reach the launcher (" + err.message + "): it stays as it is in the launcher");
            },
            status: (up, err) => {
                if (up)
                    log.core.info("options bridge connected: menu changes reach every screen and the launcher");
                else
                    log.core.warn("options bridge unreachable (" + (err && err.message) + "): menu changes apply in this screen only");
                menu.refresh();
            },
        });
        if (!started)
            log.core.warn("ignoring the registry's options bridge address: it must be http://127.0.0.1:<port>/...");
    }

    function optionsForMenu(id) {
        return optionRows.forMenu(registry.records.option.filter((r) => r.addon === id), optionsOf(id));
    }

    function conditionOf(rec) {
        const w = rec.when || (rec.data && rec.data.when);
        return w && typeof w === "object" && (typeof w.option === "string" || career.usesCareer(w)) ? w : null;
    }

    function holds(rec) {
        const w = conditionOf(rec);
        if (!w)
            return true;
        if (!career.holds(w, rec.addon))
            return false;
        if (typeof w.option !== "string")
            return true;
        const value = optionsOf(rec.addon)[w.option];
        if (Object.prototype.hasOwnProperty.call(w, "is"))
            return value === w.is;
        if (Object.prototype.hasOwnProperty.call(w, "not"))
            return value !== w.not;
        return true;
    }

    function bind(rec, apply) {
        let handle = null;
        const update = () => {
            const on = holds(rec);
            if (on && !handle) {
                try {
                    handle = apply() || { remove() { } };
                }
                catch (e) {
                    log.scoped(rec.addon).error(rec.id + ": applying it failed", e);
                    handle = { remove() { } };
                }
            }
            else if (!on && handle) {
                const h = handle;
                handle = null;
                try {
                    h.remove();
                }
                catch (e) { }
            }
        };
        update();
        if (!conditionOf(rec))
            return handle;
        const sub = bus.on("option", (e) => { if (e.addon === rec.addon) update(); }, rec.addon + "#when");
        const careerSub = career.usesCareer(conditionOf(rec)) ? bus.on("career", update, rec.addon + "#when") : null;
        return {
            remove() {
                sub.remove();
                if (careerSub)
                    careerSub.remove();
                if (handle) {
                    const h = handle;
                    handle = null;
                    h.remove();
                }
            },
        };
    }

    function addonInfo(id) {
        return registry.addons.find((a) => a.id === id) || { id, name: id, version: "", author: "", options: {}, native: [] };
    }

    function stdFor(owner) {
        if (stds.has(owner))
            return stds.get(owner);
        const std = createStd(addonInfo(owner));
        stds.set(owner, std);
        return std;
    }

    function createStd(addon) {
        const owner = addon.id;
        const base = baseUrl() + "addons/" + owner + "/";
        const options = optionsOf(owner);
        const resolve = (relative) => {
            const text = String(relative || "");
            return /^[a-z][a-z0-9+.-]*:/i.test(text) ? text : base + text.replace(/^\.?\//, "");
        };
        const t = timers(owner);
        let guardedPreact = null;
        const preactFor = () => {
            if (!modules.preact)
                return null;
            if (!guardedPreact)
                guardedPreact = guard.guardedPreact(modules.preact, owner);
            return guardedPreact;
        };
        const nativeApi = native.forAddon(owner, addon.native, (handle) => own(owner, handle));
        let std = null;
        std = Object.freeze({
            version: STD_VERSION,
            addon: Object.freeze({ id: owner, name: addon.name || owner, version: addon.version || "", author: addon.author || "", base }),
            get options() { return Object.freeze(Object.assign({}, options)); },
            setOption(key, value) {
                setOption(owner, String(key), value);
            },
            option(key, fallback) {
                return Object.prototype.hasOwnProperty.call(options, key) && options[key] !== null && options[key] !== undefined ? options[key] : fallback;
            },
            log: log.scoped(owner),
            get preact() { return preactFor(); },
            get h() { const p = preactFor(); return p ? p.h : null; },
            url: resolve,
            css(path) {
                return own(owner, style.link(resolve(path), owner));
            },
            race: wrappers.race(nativeApi, race.view),
            native: nativeApi,
            career: career.api(wrappers.career(nativeApi)),
            flow: wrappers.flow(nativeApi),
            gate: gate.forAddon(owner, native.isOpen() ? ["career.flow"] : addon.native, (handle) => own(owner, handle)),
            tracks: wrappers.tracks(),
            events: Object.freeze({
                on(name, callback) {
                    return own(owner, bus.on(name, callback, owner));
                },
                once(name, callback) {
                    const handle = bus.on(name, function () {
                        handle.remove();
                        return callback.apply(null, arguments);
                    }, owner);
                    return own(owner, handle);
                },
            }),
            ui: Object.freeze({
                mount(area, Component, props, opts) {
                    const o = opts || {};
                    const type = o.live === false ? Component : live(Component, owner, o.every);
                    return own(owner, slots.mount(area, type, Object.assign({ std }, props || {}), { keep: !!o.keep }, owner));
                },
                get areas() { return slots.names(); },
            }),
            screen: Object.freeze({
                get current() { return screen || "other"; },
                get view() { return status.view; },
                get weekend() { return weekendScreen; },
                get covered() { return covered(); },
                is(id) { return screen === id; },
            }),
            menu: Object.freeze({
                open(page) { menu.open(pageId(owner, page)); },
                close() { menu.close(); },
                get isOpen() { return menu.isOpen(); },
            }),
            every: t.every,
            after: t.after,
            game: Object.freeze({
                require: game.load,
                peek: game.peek,
                modules: () => Object.assign({}, modules),
                engine: Object.freeze(engineApi(owner)),
                data: Object.freeze({
                    get: data.get,
                    getMany: data.getMany,
                    children: data.children,
                    watch(context, prop, callback, opts) {
                        return own(owner, data.watch(context, prop, callback, opts));
                    },
                    watchChildren(context, callback, opts) {
                        return own(owner, data.watchChildren(context, callback, opts));
                    },
                }),
                hide(selector, opts) {
                    return own(owner, style.hide(selector, opts, owner));
                },
                cssText(text) {
                    return own(owner, style.text(String(text), owner));
                },
                elements: () => elements.state(),
                registry: () => JSON.parse(JSON.stringify(registry)),
            }),
        });
        return std;
    }

    function addonsForMenu() {
        return addons.map((a) => ({
            id: a.id,
            name: a.name || a.id,
            version: a.version || "?",
            author: a.author || "",
            status: a.status,
            error: a.error || "",
            kind: a.kind || [],
        }));
    }

    function slotId(name) {
        if (typeof name === "number")
            return name > 0 ? name : null;
        const slot = String(name || "").toLowerCase();
        if (Object.prototype.hasOwnProperty.call(TRACK_IDS, slot))
            return TRACK_IDS[slot];
        return /^[1-9][0-9]*$/.test(slot) ? parseInt(slot, 10) : null;
    }

    function trackIdOf(d) {
        if (typeof d.track_id === "number" && d.track_id > 0)
            return d.track_id;
        if (d.slot === "new")
            return typeof d.id === "number" && d.id > 0 ? d.id : null;
        return slotId(d.slot);
    }

    function slotsFrom(hello) {
        const caps = hello && hello.capabilities && typeof hello.capabilities === "object" ? hello.capabilities : {};
        const state = !hello ? "unavailable: Swofty Std native is not running" : (typeof caps["track.slots"] === "string" ? caps["track.slots"] : "unavailable: not armed");
        tracks.setSlots(state, hello && hello.track_slots);
        return state;
    }

    function slotsAnswer() {
        const ids = tracks.slotIds();
        return tracks.slotStatus() + (ids.length ? " (" + ids.join(", ") + ")" : "");
    }

    function slotsAgain(hello) {
        const before = { status: tracks.slotStatus(), list: tracks.slotList() };
        const was = slotsAnswer();
        slotsFrom(hello);
        const now = slotsAnswer();
        if (now === was)
            return;
        if (before.status === "ok") {
            tracks.setSlots(before.status, before.list);
            log.core.warn("Swofty Std native now answers track.slots " + now + "; the core keeps the game's start answer " + was + ", which the career's calendar and Create a Season were built on");
            return;
        }
        log.core.info("track.slots is now " + now + " (was " + was + "; Create a Season keeps the tracks it was given at boot)");
        if (tracks.slotStatus() === "ok")
            redrawLater("track.slots became ok on a reconnect");
    }

    function startNative() {
        const asking = registry.addons.filter((a) => native.wantsSocket(a.native));
        const gated = registry.records.track.map((r) => trackIdOf(r.data || {})).filter((id) => id !== null && tracks.needsSlots(id));
        native.onFirstUse(() => {
            native.onConnection((c) => {
                if (c.state === "open")
                    tellScreen();
            });
            screens.onNavigate(tellScreen);
            // Right before a new day goes in under the page, the core asks whether it is still free.
            native.listen("career.page_ask", () => freeTeller.say());
            waiting.install(native);
            unloaded.listen(native);
        });
        if (asking.length) {
            const orderer = status.view === "RaceWeekend" ? asking.find((a) => a.native.indexOf("race.control") >= 0) : null;
            native.start({ keep: true, orders: orderer ? orderer.id : null });
            log.core.info("Swofty Std native asked for by " + asking.map((a) => a.id + " (" + a.native.join(", ") + ")").join(", ") + (orderer ? "; race orders are reported for " + orderer.id : ""));
        }
        if (!gated.length)
            return Promise.resolve();
        return native.hello().then((hello) => {
            const state = slotsFrom(hello);
            const on = gated.filter((id) => tracks.allowed(id));
            const off = gated.filter((id) => !tracks.allowed(id));
            log.core.info("track.slots: " + state + (on.length ? "; tracks " + on.join(", ") + " on" : "") + (off.length ? "; tracks " + off.join(", ") + " stay out" : ""));
            native.onConnection((c) => {
                if (c.state !== "open" && c.state !== "hello")
                    return;
                native.hello().then(slotsAgain);
            });
        }).catch((e) => log.core.error("reading Swofty Std native's track.slots failed", e));
    }

    function flagSourceOf(d, id) {
        const byCountry = images.trackForCountry(d.country);
        if (byCountry !== null && byCountry !== id)
            return byCountry;
        const base = slotId(d.base);
        return base !== null && base !== id ? base : null;
    }

    function photoSourceOf(d, id) {
        if (d.levels)
            return null;
        const base = slotId(d.base);
        return base !== null && base !== id ? base : null;
    }

    function applyTrackRecords() {
        const ids = registry.records.track.map((r) => trackIdOf(r.data || {})).filter((id) => id !== null);
        if (!ids.length || status.view !== "Frontend")
            return Promise.resolve();
        return game.load(CAS_MODULE).then((cas) => {
            const list = cas && cas.CAS_AVAILABLE_TRACKS;
            if (!Array.isArray(list)) {
                log.core.warn("Create a Season: " + CAS_MODULE + " has no CAS_AVAILABLE_TRACKS in this game version");
                return;
            }
            const add = (id) => {
                if (list.indexOf(id) >= 0)
                    return;
                list.push(id);
                log.core.info("Create a Season: track " + id + " added to the track picker");
            };
            ids.filter((id) => !tracks.needsSlots(id)).forEach(add);
            const gated = ids.filter((id) => tracks.needsSlots(id));
            if (gated.length)
                slotsKnown.then(() => gated.filter((id) => tracks.allowed(id)).forEach(add));
        });
    }

    function slotLabel(slot) {
        return String(slot || "").split("_").filter(Boolean).map((w, i) => (i > 0 && (w === "of" || w === "the")) ? w : w.charAt(0).toUpperCase() + w.slice(1)).join(" ");
    }

    function tracksForMenu() {
        return registry.records.track.map((r) => {
            const owner = registry.addons.find((a) => a.id === r.addon);
            const d = r.data || {};
            const id = trackIdOf(d);
            const free = id === TRACK_IDS.sochi || id === TRACK_IDS.paul_ricard;
            const ownId = d.slot === "new";
            const icon = id === null ? null : (images.find("track." + id + ".minimap.small-light") || images.find("track." + id + ".minimap.medium"));
            return {
                addon: r.addon,
                addonName: owner ? owner.name : r.addon,
                name: d.name || r.key,
                slot: d.slot || "?",
                place: ownId ? "new track, id " + (id === null ? "?" : id) + (id !== null && tracks.allowed(id) ? "" : " (off: needs Swofty Std native's track.slots)") : (free ? "new track, " + slotLabel(d.slot) + " slot" : "replaces " + slotLabel(d.slot)),
                country: d.country || "",
                laps: typeof d.laps === "number" ? d.laps : null,
                lengthKm: typeof d.length_km === "number" ? d.length_km : null,
                icon,
                version: owner ? owner.version : "",
            };
        });
    }

    function failAddon(id, error) {
        const record = addons.find((a) => a.id === id);
        const message = error && error.message ? error.message : String(error);
        if (record) {
            if (record.status === "failed")
                return;
            record.status = "failed";
            record.error = message;
        }
        status.failed.push({ id, error: message });
        log.core.error(id + " failed", error);
        release(id);
    }

    function exported(id, name) {
        const m = entryModules.get(id);
        if (!m || typeof name !== "string")
            return null;
        const target = m.default && typeof m.default === "object" ? m.default : m;
        const value = target[name] !== undefined ? target[name] : m[name];
        return typeof value === "function" ? value : null;
    }

    function requireEntries() {
        const list = registry.addons;
        for (const a of list) {
            const errors = Array.isArray(a.errors) ? a.errors.filter((e) => typeof e === "string") : [];
            addons.push({ id: a.id, name: a.name, version: a.version, author: a.author, kind: a.kind, status: "loading", error: errors.join("; ") });
        }
        return Promise.all(list.map((a) => {
            if (!a.entry)
                return null;
            const id = entryModule(a.entry);
            if (!id) {
                failAddon(a.id, new Error("entry " + a.entry + " is not a path under swofty/"));
                return null;
            }
            return requireModule(id, ADDON_TIMEOUT_MS).then((m) => { entryModules.set(a.id, m || {}); }, (e) => failAddon(a.id, e));
        }));
    }

    function applyEarlyRecords() {
        const r = registry.records;
        strings.install(modules.Localisation, modules.System);
        strings.set("SWOFTY_MENU", { en: "SWOFTY" }, "core");
        for (const rec of r.string)
            own(rec.addon + "#records", bind(rec, () => strings.set(rec.key, rec.data, rec.addon)));
        images.setNone(baseUrl() + "img/none.svg");
        images.installTracks(modules.TrackUtil);
        images.setGate((id) => tracks.allowed(id));
        tracks.installTrackUtil(modules.TrackUtil);
        const stockTeamIcon = images.installTeams(modules.TeamLogoConfig);
        images.setMovedStaff(() => career.movedStaff());
        images.installStaff(modules.CharacterImage, modules.DataStore);
        for (const rec of r.image) {
            const seasonal = career.usesCareer(rec.data.when);
            own(rec.addon + "#records", bind(rec, () => rec.data.game ? images.set(rec.key, rec.data.game, rec.addon, true, seasonal) : images.set(rec.key, fileUrl(rec.addon, rec.data.file), rec.addon, false, seasonal)));
        }
        if (stockTeamIcon && status.view === "TeamManagement" && r.image.some((rec) => /^team\.\d+\.logo$/.test(rec.key))) {
            requireModule("project/components/Texture", ADDON_TIMEOUT_MS)
                .then((Texture) => images.installInboxTeamLogos(Texture, stockTeamIcon))
                .catch((e) => log.core.warn("the inbox team badges could not be installed", e));
        }
        let anyBase = false;
        colours.install(modules.Color && modules.Color.Color, document.body, style.text);
        for (const rec of r.colour.concat(colours.fromCareers(career.list(), r.colour, race.TEAM_HEX)))
            own(rec.addon + "#records", bind(rec, () => colours.set(rec.key, rec.data, rec.addon)));
        for (const rec of r.track) {
            const d = rec.data || {};
            const id = trackIdOf(d);
            if (id !== null && tracks.needsSlots(id))
                own(rec.addon + "#records", bind(rec, () => images.customTrack(id, rec.addon)));
            const source = id === null ? null : flagSourceOf(d, id);
            if (source !== null)
                own(rec.addon + "#records", bind(rec, () => images.flagFrom(id, source, rec.addon)));
            const photos = id === null ? null : photoSourceOf(d, id);
            if (photos !== null)
                own(rec.addon + "#records", bind(rec, () => images.photosFrom(id, photos, rec.addon)));
            const base = id === null ? null : slotId(d.base);
            if (base !== null && tracks.takesBase(id, base)) {
                anyBase = true;
                own(rec.addon + "#records", bind(rec, () => tracks.setBase(id, base, rec.addon, d.time_of_day)));
            }
        }
        let stage = null;
        if (anyBase) {
            stage = game.load(STAGE_MANAGER).then((m) => {
                if (m && !tracks.installStageManager(m))
                    log.core.warn(STAGE_MANAGER + " has no isNightTimeSession in this game version");
            });
        }
        race.setTeamImage((id) => teamLogos(id));
        race.setTeamColour(colours.primary);
        race.setText(strings.display);
        for (const rec of r.font) {
            const d = rec.data;
            const files = (Array.isArray(d.files) ? d.files : [d]).map((f) => ({ url: fileUrl(rec.addon, f.file), weight: f.weight, style: f.style }));
            own(rec.addon + "#records", bind(rec, () => fonts.register(rec.key, files, rec.addon)));
        }
        return stage;
    }

    function customTrackIds() {
        return registry.records.track.map((r) => trackIdOf(r.data || {})).filter((id) => id !== null);
    }

    function trackNameFor(token) {
        const m = /^TRACK_COUNTRY_(\d+)$/.exec(token);
        if (!m)
            return null;
        const id = Number(m[1]);
        if (customTrackIds().indexOf(id) < 0 || !tracks.allowed(id))
            return null;
        const key = "TRACK_NAME_" + id;
        return strings.lookup(key) !== undefined ? key : null;
    }

    function nameCircuitCards() {
        if (status.view !== "TeamManagement" || !customTrackIds().length)
            return Promise.resolve();
        return game.load(CIRCUIT_CARD).then((m) => {
            if (m && !strings.swapDuring(m.CircuitSuitabilityInfoPanel, trackNameFor))
                log.core.warn(CIRCUIT_CARD + " has no CircuitSuitabilityInfoPanel in this game version: the Race Targets card shows the country");
        });
    }

    function redrawStock() {
        redrawTimer = 0;
        const seen = new Set();
        let count = 0;
        try {
            for (const el of Array.from(document.querySelectorAll("*"))) {
                for (let c = el._component, depth = 0; c && depth < 10; c = c._component, ++depth) {
                    if (seen.has(c))
                        break;
                    seen.add(c);
                    if (typeof c.forceUpdate !== "function")
                        continue;
                    try {
                        c.forceUpdate();
                        count++;
                    }
                    catch (e) { }
                }
            }
        }
        catch (e) {
            log.core.warn("redrawing the game's screens failed", e);
        }
        log.core.info(redrawWhy + ": redrew " + count + " components");
    }

    function redrawLater(why) {
        if (appStarted && !redrawTimer) {
            redrawWhy = typeof why === "string" ? why : "track answers arrived after the first render";
            redrawTimer = setTimeout(redrawStock, 0);
        }
    }

    function holdEarly(stage) {
        const gated = customTrackIds().filter((id) => tracks.needsSlots(id));
        const waits = [];
        if (stage) {
            waits.push(stage);
            stage.then(() => redrawLater());
        }
        if (gated.length) {
            waits.push(slotsKnown);
            slotsKnown.then(() => { if (gated.some((id) => tracks.allowed(id))) redrawLater(); });
        }
        const start = () => {
            if (appStarted)
                return;
            appStarted = true;
            earlyDone();
        };
        if (!waits.length)
            return start();
        const timer = setTimeout(() => {
            if (!appStarted)
                log.core.info("track answers not ready after " + EARLY_HOLD_MS / 1000 + " s: the view starts now and redraws when they arrive");
            start();
        }, EARLY_HOLD_MS);
        Promise.all(waits).then(() => { clearTimeout(timer); start(); }, () => { clearTimeout(timer); start(); });
    }

    function teamLogos(id) {
        const out = {};
        const TL = modules.TeamLogoConfig;
        const pick = (fn) => {
            try {
                const v = TL && typeof TL[fn] === "function" ? TL[fn](id) : null;
                if (typeof v !== "string" || !v)
                    return null;
                if (v.indexOf("'") >= 0)
                    return v;
                const file = v.substring(v.lastIndexOf("/") + 1);
                const path = v.substring(0, v.lastIndexOf("/") + 1);
                return "Texture2D'/Game/UITextures/" + path + file + "." + file + "'";
            }
            catch (e) {
                return null;
            }
        };
        out.small = pick("getSmallIconURLForFTeam");
        out.medium = pick("getIconURLForFTeam");
        out.large = pick("getLargeIconURLForFTeam");
        return out;
    }

    function elementComponent(rec) {
        const component = exported(rec.addon, rec.data.component);
        if (!component && entryModules.has(rec.addon))
            failAddon(rec.addon, new Error("ui.element " + rec.key + ": the entry module exports no " + rec.data.component));
        return component;
    }

    function applyElementRecords() {
        const list = registry.records["ui.element"];
        if (!list.length)
            return Promise.resolve();
        if (!elements.install(modules.preact)) {
            log.core.error("the game's Preact is not available: ui.element records are off");
            return Promise.resolve();
        }
        elements.setStd(stdFor);
        return elements.prepare(status.view, list.map((rec) => rec.key)).then(() => {
            for (const rec of list) {
                if (!elements.CATALOGUE[rec.key]) {
                    log.scoped(rec.addon).warn("there is no stock element " + rec.key + " (the catalogue is in std/README.md)");
                    continue;
                }
                if (elements.CATALOGUE[rec.key].view !== status.view)
                    continue;
                const mode = rec.data.mode;
                if (mode === "hide" || mode === "overlay") {
                    if (mode === "overlay" && !elementComponent(rec))
                        continue;
                    own(rec.addon, bind(rec, () => elements.hide(rec.key, rec.addon, mode === "overlay")));
                    continue;
                }
                const component = elementComponent(rec);
                if (component)
                    own(rec.addon, bind(rec, () => elements.replace(rec.key, component, rec.data.props, rec.data.live, rec.addon)));
            }
        });
    }

    function mountOverlays() {
        for (const rec of registry.records["ui.element"]) {
            const def = elements.CATALOGUE[rec.key];
            if (rec.data.mode !== "overlay" || !def || def.view !== status.view)
                continue;
            const component = exported(rec.addon, rec.data.component);
            const record = addons.find((a) => a.id === rec.addon);
            if (!component || (record && record.status === "failed"))
                continue;
            const type = rec.data.live === false ? guard.guardType(modules.preact, component, rec.addon) : live(component, rec.addon);
            const props = { std: stdFor(rec.addon), data: rec.data.props || {}, element: rec.key, stock: null };
            own(rec.addon, bind(rec, () => slots.mount(elements.placeOf(rec.key), type, props, { keep: true }, rec.addon)));
        }
    }

    function applyMenuRecords() {
        for (const rec of registry.records["menu.page"]) {
            const component = exported(rec.addon, rec.data.component);
            if (!component) {
                if (entryModules.has(rec.addon))
                    failAddon(rec.addon, new Error("menu.page " + rec.key + ": the entry module exports no " + rec.data.component));
                continue;
            }
            const Live = live(component, rec.addon);
            const std = stdFor(rec.addon);
            own(rec.addon, bind(rec, () => menu.addPage({
                id: rec.key,
                title: String(rec.data.title || rec.key),
                order: Number(rec.data.order) || 0,
                render: (props) => modules.preact.h(Live, Object.assign({ std }, props)),
            }, rec.addon)));
        }
        let n = 0;
        for (const rec of registry.records["menu.entry"]) {
            const d = rec.data;
            let label = String(d.label || rec.key);
            if (!(label.charAt(0) === "[" && label.charAt(label.length - 1) === "]")) {
                const key = "SWOFTY_ENTRY_" + (n++);
                strings.set(key, { en: label }, rec.addon);
                label = "[" + key + "]";
            }
            const target = d.opens === "swofty" ? null : pageId(rec.addon, d.opens);
            own(rec.addon, bind(rec, () => entry.addEntry({ label, icon: d.icon ? fileUrl(rec.addon, d.icon) : null, onSelect: () => menu.open(target) }, rec.addon)));
        }
    }

    function callLoads() {
        return registry.addons.reduce((chain, a) => chain.then(() => {
            const record = addons.find((x) => x.id === a.id);
            if (!record || record.status === "failed")
                return null;
            const m = entryModules.get(a.id);
            if (!m) {
                record.status = "loaded";
                return null;
            }
            const load = typeof m === "function" ? m
                : typeof m.load === "function" ? m.load
                    : m.default && typeof m.default.load === "function" ? m.default.load
                        : null;
            const started = Date.now();
            return Promise.resolve().then(() => load ? load(stdFor(a.id)) : null).then(() => {
                if (record.status === "failed")
                    return;
                record.status = "loaded";
                status.loaded.push(a.id);
                log.core.info("loaded " + a.id + " " + (a.version || "") + " in " + (Date.now() - started) + " ms");
            }).catch((e) => failAddon(a.id, e));
        }), Promise.resolve());
    }

    function playerCarIds() {
        const out = [];
        for (const name of ["PlayerCar1", "PlayerCar2"]) {
            const id = data.get(["RaceSim", name], "index", null);
            if (typeof id === "number" && id >= 0)
                out.push(id);
        }
        return out;
    }

    function radioPage(context) {
        const v = data.getMany(context, ["staffID", "text", "duration", "isVoiced", "sortField"]);
        if (typeof v.text !== "string" || v.text === "[STRING_LITERAL:Value=||]")
            return null;
        const staffId = typeof v.staffID === "number" ? v.staffID : null;
        const d = typeof v.duration === "number" ? v.duration : 3000;
        const nameKey = staffId === null ? null : data.get(["Staff", String(staffId)], "fullName", null);
        return {
            text: strings.display(v.text).value,
            textKey: v.text,
            staffId,
            name: strings.display(nameKey).value,
            nameKey: typeof nameKey === "string" ? nameKey : null,
            driver: staffId !== null && data.get(["Staff", String(staffId)], "staffType", null) === 0,
            seconds: d > 100 ? d / 1000 : d,
            voiced: !!v.isVoiced,
            order: typeof v.sortField === "number" ? v.sortField : 0,
        };
    }

    function teamRadio(context, paused) {
        if (!Array.isArray(context)) {
            log.core.info("team radio: the game sent no context");
            return;
        }
        const ctx = context.map(String);
        const v = data.getMany(ctx, ["commReceiverCarID", "type", "dilemma"]);
        const receiver = typeof v.commReceiverCarID === "number" ? v.commReceiverCarID : -1;
        const dilemma = paused && typeof v.dilemma === "number" ? v.dilemma : 0;
        const cars = receiver === -1 ? playerCarIds() : [receiver];
        log.core.info("team radio: receiver " + receiver + ", cars [" + cars.join(", ") + "], paused " + !!paused
            + ", dilemma " + v.dilemma + ", type " + v.type);
        for (const carId of cars) {
            const pages = ctx.concat(["PagesCar", String(carId)]);
            let done = false;
            let watcher = null;
            let timer = 0;
            const finish = (keys, ending) => {
                if (done)
                    return;
                done = true;
                clearTimeout(timer);
                if (watcher)
                    watcher.remove();
                const lines = keys.map((k) => radioPage(pages.concat(String(k)))).filter(Boolean).sort((a, b) => a.order - b.order);
                const first = lines[0] || null;
                log.core.info("team radio: car " + carId + ", " + keys.length + " page(s), " + lines.length + " line(s), ended by the " + ending);
                bus.emit("team-radio", {
                    carId,
                    driverId: data.get(["RaceSim", "RaceStandings", String(carId)], "driverID", null),
                    needsAnswer: !!paused && dilemma !== 0,
                    lines: lines.map((l) => ({ text: l.text, textKey: l.textKey, staffId: l.staffId, name: l.name, nameKey: l.nameKey, driver: l.driver, seconds: l.seconds, voiced: l.voiced })),
                    type: typeof v.type === "number" ? v.type : null,
                    dilemma,
                    paused: !!paused,
                    staffId: first ? first.staffId : null,
                    duration: lines.reduce((t, l) => t + l.seconds, 0),
                    voiced: !!(first && first.voiced),
                });
            };
            watcher = data.watchChildren(pages, (keys) => { if (keys.length) finish(keys, "watcher"); }, { sort: "sortField" });
            timer = setTimeout(() => finish(data.children(pages, { prop: "text", limit: 8 }), "1.5 s probe"), 1500);
        }
    }

    function listenToGame() {
        const Engine = modules.Engine;
        if (!Engine || !Engine.addListener)
            return;
        const emit = (name, payload) => bus.emit(name, payload);
        try {
            Engine.addListener("UpdateFlag", (context) => {
                try {
                    race.flagFrom(Array.isArray(context) ? context : ["RaceSim", "FlagState"], emit);
                }
                catch (e) {
                    log.core.error("flag update failed", e);
                }
            });
            Engine.addListener("ShowTeamComms", (context, paused) => {
                try {
                    teamRadio(context, paused);
                }
                catch (e) {
                    log.core.error("team radio event failed", e);
                }
            });
            Engine.addListener("OnPitstopNotification", () => {
                try {
                    const v = data.getMany(["RaceSim", "PitStopNotification"], ["driverID", "pitStopTime"]);
                    const driverId = typeof v.driverID === "number" ? v.driverID : null;
                    const car = driverId === null ? null : race.view.carOfDriver(driverId);
                    emit("pit-time", { carId: car ? car.carId : null, driverId, seconds: typeof v.pitStopTime === "number" ? v.pitStopTime : null, fastest: true });
                }
                catch (e) {
                    log.core.error("pit time event failed", e);
                }
            });
        }
        catch (e) {
            log.core.warn("cannot listen to the game's race events", e);
        }
    }

    let weekendScreen = null;
    const UNCOVERED = ["Race", "Practice"];

    const readWeekendScreen = () => navigatedTo(modules.RaceWeekendNavigation, modules.RaceWeekendScreens);
    const readManagementScreen = () => navigatedTo(modules.TeamManagementNavigation, modules.TeamScreens);

    function navigatedTo(nav, screensOf) {
        const ids = screensOf && screensOf.ScreenID;
        if (!nav || typeof nav.get !== "function" || !ids)
            return null;
        try {
            const name = ids[nav.get()];
            return typeof name === "string" ? name : null;
        }
        catch (e) {
            return null;
        }
    }

    function covered() {
        return weekendScreen !== null && UNCOVERED.indexOf(weekendScreen) < 0;
    }

    // The native side loads a career only over a screen that stands still, so it hears of every step the player takes, one
    // between two screens of the same name too.
    const screenTeller = screens.teller(() => screens.nativeId(screen, readWeekendScreen()), (id) => native.tell("screen", { id }));

    const freeTeller = screens.teller(() => screens.free(screen, readManagementScreen()), (free) => native.tell("page_free", { free }));

    function tellScreen() {
        screenTeller.say();
        freeTeller.say();
    }

    function detectScreen() {
        const next = screens.detect();
        const nextWeekend = readWeekendScreen();
        if (next === screen && nextWeekend === weekendScreen) {
            screenTeller.check();
            freeTeller.check();
            return;
        }
        const previous = screen;
        const previousWeekend = weekendScreen;
        weekendScreen = nextWeekend;
        if (next !== screen) {
            screen = next;
            style.setScreen(next);
            slots.setScreen(next);
            entry.setScreen(next);
        }
        tellScreen();
        bus.emit("screen", { id: next, previous, view: status.view, weekend: nextWeekend, previousWeekend, covered: covered() });
    }

    function watchOptionStore() {
        const now = () => {
            try {
                syncOptions(true);
            }
            catch (e) {
                log.core.error("re-reading the options failed", e);
            }
        };
        try {
            window.addEventListener("storage", (e) => { if (!e || !e.key || e.key === OPTIONS_STORE) now(); });
            window.addEventListener("focus", now);
            document.addEventListener("visibilitychange", () => { if (!document.hidden) now(); });
        }
        catch (e) { }
    }

    const sessionSeen = { kind: null, since: 0, samples: 0, drs: 0, mode: 0, deploy: 0, charge: 0, wet: 0 };

    function flushSessionSeen() {
        if (sessionSeen.samples)
            log.core.info("session seen: " + sessionSeen.kind + ", " + sessionSeen.samples + " samples of the player's cars, DRS state at most " + sessionSeen.drs
                + ", ERS mode at most " + sessionSeen.mode + ", ERS deploy at most " + sessionSeen.deploy + ", ERS charge at most " + sessionSeen.charge
                + ", water on track at most " + sessionSeen.wet);
        Object.assign(sessionSeen, { samples: 0, drs: 0, mode: 0, deploy: 0, charge: 0, wet: 0 });
    }

    function watchSession() {
        const s = race.view.session;
        const kind = s.inSession ? s.stageName : null;
        if (kind !== sessionSeen.kind) {
            flushSessionSeen();
            sessionSeen.kind = kind;
            if (kind) {
                const resumed = s.lap > 1 || s.raceTime > 30;
                log.core.info("session: " + kind + (resumed ? " resumed" : " started") + " (lap " + s.lap + ", race time " + s.raceTime
                    + "), PlayerCar1/2 [" + playerCarIds().join(", ") + "]");
            }
        }
        if (!kind)
            return;
        if (Date.now() - sessionSeen.since > 60000) {
            flushSessionSeen();
            sessionSeen.since = Date.now();
        }
        for (const p of race.view.player) {
            sessionSeen.samples++;
            sessionSeen.drs = Math.max(sessionSeen.drs, Number(p.drs) || 0);
            sessionSeen.mode = Math.max(sessionSeen.mode, Number(p.ersMode) || 0);
            sessionSeen.deploy = Math.max(sessionSeen.deploy, Number(p.ersDeploy) || 0);
            sessionSeen.charge = Math.max(sessionSeen.charge, Number(p.ersCharge) || 0);
        }
        sessionSeen.wet = Math.max(sessionSeen.wet, Number(s.wetness) || 0);
    }

    function poll() {
        if (quiet.gate("the core poll"))
            return;
        try {
            detectScreen();
            syncOptions(false);
            data.poll();
            race.poll((name, payload) => bus.emit(name, payload));
            watchSession();
            bus.emit("poll", { time: Date.now() });
        }
        catch (e) {
            log.core.error("poll failed", e);
        }
    }

    function frame(now) {
        frameRequested = false;
        if (!bus.count("frame"))
            return;
        const dt = lastFrame ? (now - lastFrame) / 1000 : 0;
        lastFrame = now;
        bus.emit("frame", { time: now, dt });
        requestFrame();
    }

    function requestFrame() {
        if (frameRequested || !bus.count("frame"))
            return;
        frameRequested = true;
        try {
            requestAnimationFrame(frame);
        }
        catch (e) {
            frameRequested = false;
        }
    }

    function coreInfo() {
        return {
            version: VERSION,
            std: STD_VERSION,
            addons: addonsForMenu,
            tracks: tracksForMenu,
            launcher: () => registry.launcher || "",
            view: () => status.view,
            screen: () => screen || "other",
            options: optionsForMenu,
            setOption,
            bridged: () => bridge.connected(),
        };
    }

    function wait(test, timeoutMs, what) {
        return new Promise((resolve) => {
            const started = Date.now();
            const check = () => {
                let ok = false;
                try {
                    ok = !!test();
                }
                catch (e) { }
                if (ok)
                    return resolve(true);
                if (Date.now() - started > timeoutMs) {
                    log.core.warn("gave up waiting for " + what + " after " + timeoutMs + " ms");
                    return resolve(false);
                }
                setTimeout(check, 100);
            };
            check();
        });
    }

    function withTimeout(promise, timeoutMs, what) {
        return new Promise((resolve) => {
            const timer = setTimeout(() => {
                log.core.warn("gave up waiting for " + what + " after " + timeoutMs + " ms");
                resolve(false);
            }, timeoutMs);
            Promise.resolve(promise).then(() => {
                clearTimeout(timer);
                resolve(true);
            }, (e) => {
                clearTimeout(timer);
                log.core.warn(what + " failed", e);
                resolve(false);
            });
        });
    }

    function appRendered() {
        const body = document.body;
        if (!body)
            return false;
        for (let node = body.firstElementChild; node; node = node.nextElementSibling) {
            if (!node.hasAttribute("data-swofty") && node.tagName !== "SCRIPT")
                return true;
        }
        return false;
    }

    function loadModules(map) {
        const ids = Object.keys(map);
        return game.loadAll(ids.map((k) => map[k])).then((loaded) => {
            for (const k of ids)
                modules[k] = loaded[map[k]];
        });
    }

    function installHome() {
        if (status.view !== "Frontend")
            return null;
        return home.install({
            preact: modules.preact,
            root: uiRoot(),
            home: registry.home,
            bridge: registry.bridge,
            decorate: entry.decorate,
            redraw: entry.refreshMainMenu,
        }).catch((e) => log.core.error("the home panel failed", e));
    }

    function reportLoopback() {
        const s = http.stats();
        if (s.started && !quiet.gate("the loopback report"))
            log.core.info("loopback: " + s.started + " requests, one at a time; " + s.timedOut + " timed out, " + s.dropped + " dropped, "
                + s.refused + " refused, at most " + s.maxWaiting + " waiting");
        setTimeout(reportLoopback, LOOPBACK_REPORT_MS);
    }

    function installCareers() {
        const asks = [];
        if (registry.records["car.look"].length)
            asks.push("career.looks");
        if (registry.records["race.rules"].length)
            asks.push("race.rules");
        if (asks.length)
            career.setNative(native.forAddon("swofty.std.career", asks, null));
        if (status.view === "Frontend")
            return picker.install({ uiRoot: uiRoot(), base: baseUrl() }).catch((e) => log.core.error("the season picker failed to install", e));
        career.resolveLoaded(null);
        career.registerCover(building);
        career.resumeCreated();
        const notice = unloaded.install({ modules }).catch((e) => log.core.error("the notice for a room's career that did not load failed to install", e));
        if (status.view === "TeamManagement")
            return Promise.all([
                notice,
                stop.install({ modules, registry, tracks, trackIdOf, data }).catch((e) => log.core.error("the weekend stop failed to install", e)),
                progressive.install({ modules }).catch((e) => log.core.error("the progressive notice failed to install", e)),
                continueLog.install({ modules }).catch((e) => log.core.error("the Continue button log failed to install", e)),
            ]);
        if (status.view === "RaceWeekend")
            return Promise.all([
                notice,
                left.install({ modules, native }).catch((e) => log.core.error("the notice for a room that was left failed to install", e)),
            ]);
        return notice;
    }

    const CAREER_FIRST_WAIT_MS = 3000;
    // Whether opening a career waits up to 16 s for its season cars. Off until a season career has been opened that way in the
    // game, by Continue and from the load list.
    const WAIT_FOR_CARS = false;

    function boot() {
        status.view = viewName();
        gate.setView(status.view);
        http.guardPage();
        setTimeout(reportLoopback, LOOPBACK_FIRST_REPORT_MS);
        log.core.info("Swofty Std " + STD_VERSION + " (core " + VERSION + ") starting in " + status.view + " (" + baseUrl() + ")");
        try {
            style.link(baseUrl() + "css/core.css", "core-css");
        }
        catch (e) {
            log.core.error("cannot load the core's stylesheet", e);
        }
        bus.onListen = (name) => { if (name === "frame") requestFrame(); };
        return Promise.all([loadRegistry(), loadModules(EARLY_MODULES)]).then((results) => {
            registry = results[0];
            native.setOpen(registry.api === true);
            career.setup(registry, bus);
            if (WAIT_FOR_CARS) {
                career.waitForCars(true);
                native.bePatient(true);
            }
            if (status.view === "Frontend")
                picker.guard();
            log.setMirror(native.log);
            native.onConnection(log.drain);
            if (registry.log && registry.log.url)
                log.setSink(registry.log.url);
            startBridge();
            slotsKnown = startNative();
            if (registry.core && registry.core !== VERSION)
                log.core.warn("the registry was built for core " + registry.core + " but core " + VERSION + " is running");
            const known = status.view === "Frontend" ? null : Promise.race([
                career.resolveLoaded(null).catch(() => null),
                new Promise((resolve) => setTimeout(resolve, CAREER_FIRST_WAIT_MS)),
            ]);
            return Promise.resolve(known).then(() => {
                let stage = null;
                try {
                    stage = applyEarlyRecords();
                }
                catch (e) {
                    log.core.error("applying strings, images and fonts failed", e);
                }
                holdEarly(stage);
                return requireEntries();
            });
        }).then(() => applyElementRecords().catch((e) => log.core.error("applying ui.element records failed", e))).then(() => {
            const Engine = modules.Engine;
            return Engine && Engine.whenReady ? withTimeout(Engine.whenReady, ENGINE_TIMEOUT_MS, "Engine.whenReady") : true;
        }).then(() => loadModules(Object.assign({}, LATE_MODULES, VIEW_MODULES[status.view]))).then(() => {
            data.attach(modules.DataStore, modules.DataStoreHelper);
            if (status.view === "RaceWeekend" && modules.Engine && modules.Engine.sendEvent)
                race.setSender((name, arg) => modules.Engine.sendEvent(name, arg));
            race.setStageNames(modules.GameTypes);
            listenToGame();
            if (!modules.preact) {
                log.core.error("the game's Preact is not available: areas and the SWOFTY menu are off");
                return null;
            }
            slots.setView(status.view);
            slots.attach(modules.preact);
            menu.setup(modules.preact, coreInfo());
            menu.install();
            try {
                applyMenuRecords();
            }
            catch (e) {
                log.core.error("applying menu records failed", e);
            }
            nameCircuitCards().catch((e) => log.core.error("naming custom tracks on the circuit cards failed", e));
            const tracks = applyTrackRecords().catch((e) => log.core.error("applying track records failed", e));
            if (status.view === "Frontend")
                return Promise.all([tracks, entry.prepare(modules, menu, baseUrl()).catch((e) => log.core.error("cannot prepare the SWOFTY button", e))]);
            return tracks;
        }).then(() => {
            pollTimer = setInterval(poll, POLL_MS);
            watchOptionStore();
            log.core.info(registry.addons.length + " addon(s) in the registry, " + registry.records.track.length + " custom track(s)");
            const loading = callLoads();
            const rendered = wait(appRendered, RENDER_TIMEOUT_MS, "the view's first render").then(() => {
                if (!modules.preact)
                    return null;
                slots.setReady();
                try {
                    mountOverlays();
                }
                catch (e) {
                    log.core.error("mounting ui.element overlays failed", e);
                }
                poll();
                return menu.load().then(() => entry.install(modules, menu, slots, status.view, baseUrl())).then(installHome).then(installCareers);
            });
            return Promise.all([loading, rendered]);
        }).then(() => {
            for (const a of addons) {
                if (a.status === "loading")
                    a.status = "loaded";
            }
            status.booted = true;
            log.core.info("ready: " + status.loaded.length + " loaded, " + status.failed.length + " failed");
            bus.emit("ready", { loaded: status.loaded.slice(), failed: status.failed.slice() });
        }).catch((error) => {
            earlyDone();
            log.core.error("boot failed", error);
        });
    }

    exports.VERSION = VERSION;
    exports.STD_VERSION = STD_VERSION;
    exports.status = status;
    exports.stdFor = stdFor;
    exports.setOption = setOption;
    exports.early = early;
    exports.ready = new Promise((resolve) => setTimeout(() => boot().then(resolve, resolve), 0));
    try {
        window.swofty = { version: VERSION, std: STD_VERSION, status, native: native.state, gate: gate.state, stdFor, setOption, open: (page) => menu.open(page), close: () => menu.close(), log: log.lines };
    }
    catch (e) { }
});
