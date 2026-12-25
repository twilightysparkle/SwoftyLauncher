// std.gate: the session start, held on the JS side while the native core can't hold one. While held, the pre-session
// screen's Continue (the engine event PreSessionClosed) is kept from the game and reported once as start_pressed;
// start() sends the kept press, drop() forgets it (so does a std.race.puppet.begin, which steps the game into the
// host's session) and release() forgets it and stops holding. pre_session says what the pre-session screen asks for,
// read from the datastore the screen reads: a car missing parts, or a destroyed powertrain part. While a press is kept
// the native core is asked to hold the game to 60 fps (race.control frame_limit): the game draws that screen as fast as
// it can, and a wait for the room can be long. A press stays kept when the player goes back from that screen, and the
// request ends there until he returns. The core puts the limit back by itself once nobody renews the request.
// Its answer also says when no launcher is connected any more: nobody is left to send start or release then, so after a
// minute of that the hold ends by itself (alone) and the player's next press is the game's own.
// page() does the same for the event a page after a session, or a film, leaves with: the addon says at each press whether
// it is kept, and a hold that ends gives the game what it kept.
define(["require", "exports", "../lib/log", "../lib/trigger", "../lib/data", "../lib/game", "./native"], function (require, exports, log, trigger, data, game, native) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    const PRESS = "PreSessionClosed";
    const VIEW = "RaceWeekend";
    const POLL_MS = 1000;
    const NEEDED = "race.control";
    const LIMIT_CHECK_MS = 1000;
    const LIMIT_RENEW_MS = 5000;
    // The native core's own words (core.cpp), and as long as it keeps Continue for a launcher that comes back.
    const NO_LAUNCHER = "no launcher is connected";
    const ALONE_MS = 60000;
    const PART_TYPES = ["Engine", "ERS", "Gearbox", "Body", "FrontWing", "RearWing", "SidePods", "Floor", "Suspension"];
    const POWERTRAIN = [0, 1, 2];
    const DESTROYED = 3;
    const SCREENS = ["PreSession", "PreSessionDriverSetup", "PreSessionCarStrategy"];
    const PLAYER_CARS = [1, 2];
    const LEAVES = ["SkipCinematics", "SkipCarReleaseCinematics", "AdvanceToNextStage", "PostRaceSummaryClosed", "PostRacePitStopSummaryClosed"];

    let view = null;
    let holding = false;
    let reason = "";
    let holder = "";
    let kept = null;
    let limitTimer = 0;
    let limitAt = 0;
    let limitRefused = null;
    let aloneSince = 0;
    let filter = null;
    let pollTimer = 0;
    let lastNeeds = null;
    const pages = {};
    let pageFilter = null;
    const listeners = { start_pressed: [], pre_session: [], alone: [] };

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

    function limitFrames() {
        clearTimeout(limitTimer);
        limitTimer = 0;
        if (kept)
            limitTimer = setTimeout(limitFrames, LIMIT_CHECK_MS);
        if (!kept || screenShown() === false) {
            if (limitAt)
                native.callFor(holder, NEEDED, "frame_limit", { on: false });
            limitAt = 0;
            aloneSince = 0;
            return;
        }
        if (limitRefused === kept || (limitAt && Date.now() - limitAt < LIMIT_RENEW_MS))
            return;
        const press = kept;
        limitAt = Date.now();
        native.callFor(holder, NEEDED, "frame_limit", { on: true }).then((r) => {
            if (r.status === "refused" && kept === press) {
                limitRefused = press;
                limitAt = 0;
            }
            if (kept !== press)
                return;
            if (r.status !== "unavailable" || r.reason !== NO_LAUNCHER)
                aloneSince = 0;
            else if (!aloneSince)
                aloneSince = Date.now();
            else if (Date.now() - aloneSince >= ALONE_MS) {
                log.core.warn("std.gate stops holding for " + reason + ": no launcher has been connected for a minute");
                release();
                emit("alone", {});
            }
        });
    }

    function keep(args) {
        if (args[0] !== PRESS || !holding)
            return false;
        if (kept)
            return true;
        kept = Array.prototype.slice.call(args);
        const pressed = stageNow();
        log.core.info("std.gate kept the session start (" + (pressed.stage || "stage " + pressed.session_type) + ") for " + reason);
        limitFrames();
        emit("start_pressed", pressed);
        return true;
    }

    function hold(why, owner) {
        if (!kept)
            holder = owner;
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
        limitFrames();
        return { held: false, dropped: had };
    }

    function drop(why) {
        if (!kept)
            return { dropped: false };
        kept = null;
        limitFrames();
        log.core.info("std.gate dropped the kept session start (" + String(why || "dropped") + ")");
        return { dropped: true };
    }

    function start() {
        if (!kept)
            return null;
        const args = kept;
        kept = null;
        limitFrames();
        const pressed = stageNow();
        log.core.info("std.gate sends the kept session start (" + (pressed.stage || "stage " + pressed.session_type) + ")");
        trigger.send(args);
        return Object.assign({ started: true }, pressed);
    }

    function keepPage(args) {
        const page = Object.prototype.hasOwnProperty.call(pages, args[0]) ? pages[args[0]] : null;
        if (!page)
            return false;
        let keeps = false;
        try {
            keeps = page.fn() === true;
        }
        catch (e) {
            log.scoped(page.owner).error("std.gate page listener failed", e);
        }
        page.kept = keeps ? Array.prototype.slice.call(args) : null;
        return keeps;
    }

    function holdPage(event, fn, owner) {
        const page = { fn, owner, kept: null };
        const mine = () => pages[event] === page;
        const send = () => {
            if (!mine())
                return false;
            const args = page.kept || [event];
            page.kept = null;
            return trigger.send(args);
        };
        const before = pages[event];
        if (before && before.kept)
            trigger.send(before.kept);
        pages[event] = page;
        if (!pageFilter)
            pageFilter = trigger.filter(keepPage, "the pages after a session");
        return {
            get kept() { return !!page.kept; },
            send,
            drop() { page.kept = null; },
            remove() {
                if (page.kept)
                    send();
                if (mine())
                    delete pages[event];
            },
        };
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

    // Whether a pre-session screen is up; null while the game's navigation is not loaded.
    function screenShown() {
        const nav = game.peek("project/utils/RaceWeekendNavigation");
        const screens = game.peek("project/data/RaceWeekendScreens");
        if (!nav || typeof nav.get !== "function" || !screens || !screens.ScreenID)
            return null;
        const now = nav.get();
        return SCREENS.some((name) => screens.ScreenID[name] === now);
    }

    function needs() {
        if (!data.available() || !screenShown())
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
            hold: (why) => act(() => hold(why || owner, owner)),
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
            page(event, fn) {
                if (LEAVES.indexOf(event) < 0 || typeof fn !== "function")
                    throw new Error("std.gate.page takes one of " + LEAVES.join(", ") + " and a function");
                if (!allowed)
                    throw refused(owner);
                return keepHandle(holdPage(event, fn, owner));
            },
            onStartPressed: (fn) => on("start_pressed", fn),
            onPreSession: (fn) => on("pre_session", fn),
            onAlone: (fn) => on("alone", fn),
        });
    }

    exports.setView = (name) => { view = name; };
    exports.drop = drop;
    exports.forAddon = forAddon;
    exports.state = () => ({ held: holding, kept: !!kept, reason, hooked: trigger.hooked(), needs: lastNeeds === null ? null : JSON.parse(lastNeeds) });
});
