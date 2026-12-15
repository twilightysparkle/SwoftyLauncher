// std.gate: the session start, held on the JS side while the native core can't hold one. While held, the pre-session
// screen's Continue (the engine event PreSessionClosed) is kept from the game and reported once as start_pressed;
// start() sends the kept press, drop() forgets it (so does a std.race.puppet.begin, which steps the game into the
// host's session) and release() forgets it and stops holding. pre_session says what the pre-session screen asks for,
// read from the datastore the screen reads: a car missing parts, or a destroyed powertrain part.
define(["require", "exports", "../lib/log", "../lib/trigger", "../lib/data", "../lib/game"], function (require, exports, log, trigger, data, game) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    const PRESS = "PreSessionClosed";
    const VIEW = "RaceWeekend";
    const POLL_MS = 1000;
    const NEEDED = "race.control";
    const PART_TYPES = ["Engine", "ERS", "Gearbox", "Body", "FrontWing", "RearWing", "SidePods", "Floor", "Suspension"];
    const POWERTRAIN = [0, 1, 2];
    const DESTROYED = 3;
    const SCREENS = ["PreSession", "PreSessionDriverSetup", "PreSessionCarStrategy"];
    const PLAYER_CARS = [1, 2];

    let view = null;
    let holding = false;
    let reason = "";
    let kept = null;
    let filter = null;
    let pollTimer = 0;
    let lastNeeds = null;
    const listeners = { start_pressed: [], pre_session: [] };

    function emit(event, payload) {
        for (const l of listeners[event].slice()) {
            try {
                l.fn(payload);
            }
            catch (e) {
                log.scoped(l.owner).error("std.gate " + event + " listener failed", e);
            }
        }
    }

    function stageNow() {
        const stage = data.get(["Weekend"], "currentStage", null);
        const types = game.peek("project/data/GameTypes");
        const names = types && types.EWeekendStage;
        return { session_type: typeof stage === "number" ? stage : null, stage: names && typeof stage === "number" ? names[stage] || null : null };
    }

    function keep(args) {
        if (args[0] !== PRESS || !holding)
            return false;
        if (kept)
            return true;
        kept = Array.prototype.slice.call(args);
        const pressed = stageNow();
        log.core.info("std.gate kept the session start (" + (pressed.stage || "stage " + pressed.session_type) + ") for " + reason);
        emit("start_pressed", pressed);
        return true;
    }

    function hold(why) {
        reason = String(why || "an addon");
        holding = true;
        if (!filter)
            filter = trigger.filter(keep, "the pre-session screen's start");
        return { held: true, hooked: trigger.hooked() };
    }

    function release() {
        const had = !!kept;
        holding = false;
        kept = null;
        return { held: false, dropped: had };
    }

    function drop(why) {
        if (!kept)
            return { dropped: false };
        kept = null;
        log.core.info("std.gate dropped the kept session start (" + String(why || "dropped") + ")");
        return { dropped: true };
    }

    function start() {
        if (!kept)
            return null;
        const args = kept;
        kept = null;
        const pressed = stageNow();
        log.core.info("std.gate sends the kept session start (" + (pressed.stage || "stage " + pressed.session_type) + ")");
        trigger.send(args);
        return Object.assign({ started: true }, pressed);
    }

    function partName(type) {
        const types = game.peek("project/data/GameTypes");
        const name = (types && types.EPartType && types.EPartType[type]) || PART_TYPES[type] || "part_" + type;
        return name.replace(/([a-z0-9])([A-Z])/g, "$1_$2").toLowerCase();
    }

    function partTypes() {
        const types = game.peek("project/data/GameTypes");
        const e = types && types.EPartType;
        if (!e)
            return PART_TYPES.map((n, i) => i);
        return Object.keys(e).filter((k) => !isNaN(Number(k))).map(Number);
    }

    function powertrain() {
        const config = game.peek("project/modules/cars/CarBuildConfig");
        return config && Array.isArray(config.POWERTRAIN_PART_TYPES) ? config.POWERTRAIN_PART_TYPES : POWERTRAIN;
    }

    function destroyedLevel() {
        const types = game.peek("project/data/GameTypes");
        const levels = types && types.EPartDamageLevel;
        return levels && typeof levels.Destroyed === "number" ? levels.Destroyed : DESTROYED;
    }

    function onScreen() {
        const nav = game.peek("project/utils/RaceWeekendNavigation");
        const screens = game.peek("project/data/RaceWeekendScreens");
        if (!nav || typeof nav.get !== "function" || !screens || !screens.ScreenID)
            return false;
        const now = nav.get();
        return SCREENS.some((name) => screens.ScreenID[name] === now);
    }

    function needs() {
        if (!data.available() || !onScreen())
            return [];
        const out = [];
        const destroyed = destroyedLevel();
        for (const n of PLAYER_CARS) {
            const sim = data.get(["Weekend", "PlayerDrivers", "Driver" + n], "driverSimID", null);
            const car = typeof sim === "number" ? sim : n;
            const item = (type) => data.get(["Parts", "Types", String(type)], "installedOnCar" + n + "Item", null);
            if (data.get(["Parts"], "missingPartsCar" + n, false) === true) {
                for (const type of partTypes()) {
                    if (item(type) === null)
                        out.push({ car, player_car: n, part: partName(type), why: "missing" });
                }
            }
            for (const type of powertrain()) {
                const id = item(type);
                if (id !== null && data.get(["Parts", "Types", String(type), "Items", String(id)], "damageState", null) === destroyed)
                    out.push({ car, player_car: n, part: partName(type), why: "destroyed" });
            }
        }
        return out;
    }

    function poll() {
        pollTimer = 0;
        if (!listeners.pre_session.length || view !== VIEW)
            return;
        const now = needs();
        const text = JSON.stringify(now);
        if (text !== lastNeeds) {
            lastNeeds = text;
            emit("pre_session", { needs: now });
        }
        pollTimer = setTimeout(poll, POLL_MS);
    }

    function listen(event, fn, owner) {
        const entry = { fn, owner };
        listeners[event].push(entry);
        if (event === "pre_session") {
            if (lastNeeds !== null)
                setTimeout(() => { if (listeners.pre_session.indexOf(entry) >= 0) fn({ needs: JSON.parse(lastNeeds) }); }, 0);
            if (!pollTimer && view === VIEW)
                pollTimer = setTimeout(poll, 0);
        }
        return {
            remove() {
                const i = listeners[event].indexOf(entry);
                if (i >= 0)
                    listeners[event].splice(i, 1);
            },
        };
    }

    function refused(owner) {
        const err = new Error("std.gate: " + owner + " did not list " + NEEDED + " in its manifest's native permissions");
        err.status = "refused";
        err.reason = err.message.slice("std.gate: ".length);
        return err;
    }

    function forAddon(owner, list, own) {
        const allowed = Array.isArray(list) && list.indexOf(NEEDED) >= 0;
        const keepHandle = (handle) => (typeof own === "function" ? own(handle) : handle);
        const act = (fn) => (allowed ? Promise.resolve().then(fn) : Promise.reject(refused(owner)));
        const on = (event, fn) => {
            if (typeof fn !== "function")
                return { remove() { } };
            if (!allowed) {
                log.scoped(owner).warn("std.gate " + event + " needs " + NEEDED + " in the manifest's native list: it never fires for " + owner);
                return { remove() { } };
            }
            return keepHandle(listen(event, fn, owner));
        };
        return Object.freeze({
            get held() { return holding; },
            get kept() { return !!kept; },
            hold: (why) => act(() => hold(why || owner)),
            release: () => act(release),
            drop: (why) => act(() => drop(why)),
            start: () => act(() => {
                const out = start();
                if (out)
                    return out;
                const err = new Error("std.gate.start: refused (no session start is held)");
                err.status = "refused";
                err.reason = "no session start is held";
                throw err;
            }),
            needs: () => needs(),
            onStartPressed: (fn) => on("start_pressed", fn),
            onPreSession: (fn) => on("pre_session", fn),
        });
    }

    exports.setView = (name) => { view = name; };
    exports.drop = drop;
    exports.forAddon = forAddon;
    exports.state = () => ({ held: holding, kept: !!kept, reason, hooked: trigger.hooked(), needs: lastNeeds === null ? null : JSON.parse(lastNeeds) });
});
