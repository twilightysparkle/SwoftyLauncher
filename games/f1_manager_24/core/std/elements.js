define(["require", "exports", "../lib/log", "../lib/game", "../lib/guard", "../lib/events", "./race"], function (require, exports, log, game, guard, events, race) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    const RW = "project/modules/raceWeekend/";
    const CATALOGUE = {
        "race.timing_tower": { view: "RaceWeekend", module: RW + "raceStandings/RaceStandings", export: "RaceStandings", place: "weekend.left", title: "Timing tower", notes: "The live standings tower, with the lap counter at its top" },
        "race.lap_counter": { view: "RaceWeekend", module: RW + "raceStandings/RaceStandingsLapCounter", export: "RaceStandingsLapCounter", when: () => racing(), place: "weekend.top-left", title: "Lap counter", notes: "LAP n / N above the timing tower in the race and the sprint, with the flag strip under it" },
        "race.session_timer": { view: "RaceWeekend", module: RW + "raceStandings/RaceStandingsLapCounter", export: "RaceStandingsLapCounter", when: () => !racing(), place: "weekend.top-left", title: "Session timer", notes: "The time left above the timing tower in practice and qualifying (the same stock element as race.lap_counter, which it is in the race)" },
        "race.flag_banner": { view: "RaceWeekend", module: RW + "notifications/RaceControlNotification", export: ["SafetyCarNotification", "RedFlagNotification"], place: "weekend.top", title: "Flag banner", notes: "The safety car, virtual safety car and red flag pop-ups together; std.race.session.flag says which flag it is. race.safety_car_banner and race.red_flag_banner are each one of them and win over it" },
        "race.safety_car_banner": { view: "RaceWeekend", module: RW + "notifications/RaceControlNotification", export: "SafetyCarNotification", place: "weekend.top", title: "Safety car banner", notes: "The safety car and virtual safety car pop-up" },
        "race.red_flag_banner": { view: "RaceWeekend", module: RW + "notifications/RaceControlNotification", export: "RedFlagNotification", place: "weekend.top", title: "Red flag banner", notes: "The red flag pop-up" },
        "race.drs_banner": { view: "RaceWeekend", module: RW + "notifications/RaceControlNotification", export: "DRSNotification", place: "weekend.top", title: "DRS banner", notes: "The DRS enabled / disabled pop-up" },
        "race.track_banner": { view: "RaceWeekend", module: RW + "notifications/RaceControlNotification", export: "TrackConditionNotification", place: "weekend.top", title: "Track conditions banner", notes: "The track conditions pop-up" },
        "race.fastest_lap": { view: "RaceWeekend", module: RW + "notifications/BestTimeNotification", export: "BestTimeNotificationSkin", place: "weekend.top", title: "Fastest lap banner", notes: "The fastest lap pop-up, shown by the game only when one of the player's drivers sets the session's fastest lap" },
        "race.penalty_banner": { view: "RaceWeekend", module: RW + "notifications/PenaltyNotification", export: "PenaltyNotification", place: "weekend.top", title: "Penalty banner", notes: "The penalty pop-up" },
        "race.chequered_banner": { view: "RaceWeekend", module: RW + "notifications/ChequeredFlagNotification", export: "ChequeredFlagNotification", place: "weekend.top", title: "Chequered flag banner", notes: "The chequered flag pop-up" },
        "race.winner_banner": { view: "RaceWeekend", module: RW + "notifications/EndRaceNotification", export: "WinNotification", place: "weekend.top", title: "Winner banner", notes: "The pop-up for the winner as the session ends" },
        "race.last_lap_banner": { view: "RaceWeekend", module: RW + "notifications/EndRaceNotification", export: "LastLapNotification", place: "weekend.top", title: "Last lap banner", notes: "The last lap pop-up" },
        "race.start_banner": { view: "RaceWeekend", module: RW + "notifications/RaceStartedNotification", export: "RaceStartedNotification", place: "weekend.top", title: "Race start banner", notes: "The lights-out pop-up" },
        "race.pit_card": { view: "RaceWeekend", module: RW + "PitStopTimeNotification", export: "PitStopTimeNotification", place: "weekend.left", title: "Pit stop card", notes: "The pit stop time card in the left column" },
        // TeamComm renders both decision buttons inside the paused radio skin.
        "race.team_radio": { view: "RaceWeekend", module: RW + "driverPanel/teamComms/TeamCommSkin", export: "TeamCommSkin", when: (p) => !p || !/(?:^|\s)paused(?:\s|$)/.test(p.modifiers), place: "weekend.bottom", title: "Team radio", notes: "The team radio message box (also in the strategy screens). Dilemma choices stay with the game's own panel" },
        "race.results": { view: "RaceWeekend", module: RW + "postRaceSummary/PostRaceTable", export: "PostRaceTable", when: (p) => !p || p.tableType !== 13, place: "weekend.center", title: "Results table", notes: "The results table after practice, qualifying, sprint and race, and in the session overview" },
        "race.starting_grid": { view: "RaceWeekend", module: RW + "postRaceSummary/PostRaceTable", export: "PostRaceTable", when: (p) => !!p && p.tableType === 13, place: "weekend.center", title: "Starting grid", notes: "The starting grid table in the session overview" },
        "race.intro_banner": { view: "RaceWeekend", module: RW + "RaceIntroBanner", export: "RaceIntroBanner", place: "weekend.top", title: "Race intro banner", notes: "The round / circuit banner in the weekend cinematics" },
        "race.weather": { view: "RaceWeekend", module: RW + "viewPanel/WeatherData", export: "WeatherData", place: "weekend.right", title: "Weather", notes: "Time of day, air temperature and weather in the race view panel" },
        "race.track_conditions": { view: "RaceWeekend", module: RW + "viewPanel/TrackData", export: "TrackData", place: "weekend.right", title: "Track conditions", notes: "Track temperature, water, rubber and grip in the race view panel" },
        "race.minimap": { view: "RaceWeekend", module: RW + "viewPanel/LiveView", export: "LiveView", place: "weekend.right", title: "Live minimap", notes: "The live track map in the race view panel" },
        "race.sim_speed": { view: "RaceWeekend", module: RW + "SimSpeedDisplay", export: "SimSpeedDisplay", place: "weekend.top", title: "Sim speed pop-up", notes: "The pause / speed indicator shown when the sim speed changes" },
        "menu.news": { view: "Frontend", module: "project/components/Carousel", export: "Carousel", when: (p) => !!p && p.rootClassName === "MainMenu_carousel", place: "menu.right", title: "Main menu news", notes: "The news / DLC carousel on the right of the main menu" },
    };

    function racing() {
        const kind = race.session.kind;
        return kind === "race" || kind === "sprint";
    }

    function exportsOf(def) {
        return Array.isArray(def.export) ? def.export : [def.export];
    }

    let preact = null;
    let originalH = null;
    let view = null;
    let stdFor = null;
    const byClass = new Map();
    const active = new Map();

    function setStd(fn) {
        stdFor = fn;
    }

    function entryFor(id) {
        let e = active.get(id);
        if (!e) {
            e = { id, replace: null, hides: [] };
            active.set(id, e);
        }
        return e;
    }

    function resolve(Stock, attributes) {
        const list = byClass.get(Stock);
        if (!list)
            return undefined;
        for (const id of list) {
            const def = CATALOGUE[id];
            let applies = true;
            if (def.when) {
                try {
                    applies = def.when(attributes);
                }
                catch (e) {
                    applies = false;
                }
            }
            if (!applies)
                continue;
            const e = active.get(id);
            if (!e)
                continue;
            if (e.replace)
                return e.replace;
            if (e.hides.length)
                return null;
        }
        return undefined;
    }

    function install(p) {
        if (!p || typeof p.h !== "function")
            return false;
        if (preact === p)
            return true;
        preact = p;
        originalH = p.h;
        const h = originalH;
        const wrapped = function (nodeName, attributes) {
            if (typeof nodeName === "function" && byClass.size && byClass.has(nodeName)) {
                const r = resolve(nodeName, attributes);
                if (r === null)
                    return null;
                if (r) {
                    const args = Array.prototype.slice.call(arguments);
                    args[0] = r.Wrapper;
                    args[1] = { __stock: nodeName, __props: attributes || null, key: attributes && attributes.key };
                    return h.apply(this, args);
                }
            }
            return h.apply(this, arguments);
        };
        wrapped.__swofty = true;
        p.h = wrapped;
        if (p.createElement === originalH)
            p.createElement = wrapped;
        return true;
    }

    function makeWrapper(id, owner, component, data, live) {
        const Guarded = guard.guardType(preact, component, owner);
        let failedOnce = false;
        return class SwoftyElement extends preact.Component {
            componentDidMount() {
                if (live !== false) {
                    this.sub = events.bus.on("poll", () => {
                        this.tick = (this.tick || 0) + 1;
                        this.forceUpdate();
                    }, owner);
                }
            }
            componentWillUnmount() {
                if (this.sub)
                    this.sub.remove();
            }
            render(props) {
                try {
                    return originalH(Guarded, { std: stdFor ? stdFor(owner) : null, data: data || {}, element: id, stock: props.__props || {}, tick: this.tick || 0 });
                }
                catch (e) {
                    if (!failedOnce)
                        log.scoped(owner).error("drawing " + id + " failed, showing the game's own", e);
                    failedOnce = true;
                    return originalH(props.__stock, props.__props);
                }
            }
        };
    }

    function prepare(viewName, ids) {
        view = viewName;
        const wanted = ids.filter((id) => CATALOGUE[id] && CATALOGUE[id].view === viewName);
        const modules = Array.from(new Set(wanted.map((id) => CATALOGUE[id].module)));
        return game.loadAll(modules).then((loaded) => {
            for (const id of wanted) {
                const def = CATALOGUE[id];
                const mod = loaded[def.module];
                for (const name of exportsOf(def)) {
                    const Stock = mod && mod[name];
                    if (typeof Stock !== "function") {
                        log.core.warn("element " + id + ": " + def.module + " has no " + name + " in this game version");
                        continue;
                    }
                    const list = byClass.get(Stock) || [];
                    if (list.indexOf(id) < 0)
                        list.push(id);
                    list.sort((a, b) => exportsOf(CATALOGUE[a]).length - exportsOf(CATALOGUE[b]).length);
                    byClass.set(Stock, list);
                }
            }
        });
    }

    function hide(id, owner, overlay) {
        if (!CATALOGUE[id]) {
            log.scoped(owner).warn("there is no stock element " + id);
            return null;
        }
        const e = entryFor(id);
        const token = { owner, overlay: !!overlay };
        e.hides.push(token);
        return { remove() { const i = e.hides.indexOf(token); if (i >= 0) e.hides.splice(i, 1); } };
    }

    function replace(id, component, data, live, owner) {
        if (!CATALOGUE[id]) {
            log.scoped(owner).warn("there is no stock element " + id);
            return null;
        }
        if (typeof component !== "function") {
            log.scoped(owner).error("element " + id + ": the component is not a function or class");
            return null;
        }
        if (!preact) {
            log.scoped(owner).error("element " + id + ": the game's Preact is not available");
            return null;
        }
        const e = entryFor(id);
        if (e.replace && e.replace.owner !== owner)
            log.core.warn("element " + id + ": " + owner + " replaces " + e.replace.owner + "'s drawing");
        const r = { owner, Wrapper: makeWrapper(id, owner, component, data, live) };
        e.replace = r;
        return { remove() { if (e.replace === r) e.replace = null; } };
    }

    function removeOwner(owner) {
        for (const e of active.values()) {
            if (e.replace && e.replace.owner === owner)
                e.replace = null;
            e.hides = e.hides.filter((t) => t.owner !== owner);
        }
    }

    function state() {
        const out = [];
        for (const e of active.values()) {
            if (e.replace || e.hides.length)
                out.push({ id: e.id, replacedBy: e.replace ? e.replace.owner : null, overlaidBy: e.hides.filter((t) => t.overlay).map((t) => t.owner), hiddenBy: e.hides.filter((t) => !t.overlay).map((t) => t.owner) });
        }
        return out;
    }

    exports.CATALOGUE = CATALOGUE;
    exports.install = install;
    exports.prepare = prepare;
    exports.hide = hide;
    exports.replace = replace;
    exports.removeOwner = removeOwner;
    exports.setStd = setStd;
    exports.state = state;
    exports.ids = () => Object.keys(CATALOGUE);
    exports.catalogue = () => Object.keys(CATALOGUE).map((id) => ({ id, view: CATALOGUE[id].view, place: CATALOGUE[id].place, title: CATALOGUE[id].title, notes: CATALOGUE[id].notes }));
    exports.placeOf = (id) => CATALOGUE[id] ? CATALOGUE[id].place || "weekend" : null;
});
