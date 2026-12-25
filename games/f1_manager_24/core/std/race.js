define(["require", "exports", "../lib/data"], function (require, exports, data) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    const FLAGS = {
        0: "none",
        1: "session-end",
        2: "chequered",
        3: "session-start",
        4: "red",
        12: "safety-car",
        13: "safety-car-ending",
        14: "safety-car-ended",
        15: "vsc",
        16: "vsc-ending",
        17: "vsc-ended",
        89: "yellow",
        161: "yellow-ended",
        162: "red-ended",
    };
    const KINDS = {
        P1: "practice", P2: "practice", P3: "practice",
        Q1: "qualifying", Q2: "qualifying", Q3: "qualifying",
        SQ1: "sprint-qualifying", SQ2: "sprint-qualifying", SQ3: "sprint-qualifying",
        Sprint: "sprint",
        Race: "race",
    };
    const SESSION_STATES = {
        0: "inactive",
        1: "active",
        2: "waiting-for-lights",
        3: "chequered",
        4: "finishing",
        5: "finished",
    };
    const TYRES = { 0: "hard", 1: "medium", 2: "soft", 3: "inter", 4: "wet" };
    const STATUS = { 0: "running", 1: "finished", 2: "lapped", 3: "dnf" };
    const SECTOR_STATES = {
        0: "open",
        1: "done",
        2: "session-best",
        3: "personal-best",
        4: "pit-out",
        5: "race-start",
        6: "stopped",
        7: "pit-in",
        8: "personal-best",
    };
    const WEEKEND_TYPES = { 0: "normal", 1: "sprint", 2: "rqf" };
    const CAR_PROPS = ["carID", "driverID", "racePosition", "startingPosition", "lapCount", "lapsBehind", "timeDeltaFromLead",
        "bestLapTime", "lastLapTime", "sector1Time", "sector2Time", "sector3Time", "sector1State", "sector2State", "sector3State",
        "tyresType", "tyreWearPercentage", "pitStopHadNum", "inPits", "inGarage", "penaltyTime", "hasFinished",
        "raceCompleteState", "isPlayer", "lapType"];
    const DRIVER_PROPS = ["driverFirstName", "driverLastName", "driverFullName", "driverCode", "teamID", "staffID"];
    const TEAM_PROPS = ["teamName", "formula", "driver1ID", "driver2ID"];
    const PLAYER_PROPS = ["index", "driverIndex", "racePos", "lapCount", "speed", "gear", "RPM", "DRSState", "ersState",
        "ersCharge", "ersDeploy", "batteryPercentage", "fuelPercentage", "lapsWithFuelLoad", "distanceToPit", "isFinalLapOfRace"];
    const SIM_PROPS = ["sessionState", "currentLap", "overallLaps", "timeRemaining", "isSimPaused", "safetyCarActive",
        "virtualSafetyCarActive", "fastestLapTime", "fastestLapDriverID", "focusedDriver", "trackTemp", "ambientTemp",
        "waterOnTrack", "playerTeamID", "raceTime"];
    const STANDINGS_PROPS = ["driverID", "pointGain"];
    const POST_PROPS = ["driverID", "pointGain", "totalRaceTime"];
    const LAP_WARMUP = 4;
    const QUALIFYING = ["qualifying", "sprint-qualifying"];
    const TEAM_HEX = { 1: "#E8002D", 2: "#FF8000", 3: "#3671C6", 4: "#27F4D2", 5: "#0093CC", 6: "#64C4FF", 7: "#B6BABD", 8: "#6692FF", 9: "#52E252", 10: "#229971" };
    const MAX_CARS = 40;

    let stageNames = null;
    let sender = null;
    let teamImage = null;
    let ownColour = () => null;
    let textOf = (raw) => ({ value: typeof raw === "string" && raw !== "" ? raw : null, ok: true });
    const initialSession = {
        stage: null,
        stageName: null,
        label: null,
        labelKey: null,
        acronym: null,
        acronymKey: null,
        kind: null,
        state: null,
        inWeekend: false,
        inSession: false,
        weekendType: null,
        lap: null,
        totalLaps: null,
        timeRemaining: null,
        raceTime: null,
        redFlag: false,
        cutoff: null,
        sprint: false,
        paused: false,
        flag: Object.freeze({ type: 0, name: "none", sector: null }),
        safetyCar: false,
        vsc: false,
        fastestLap: null,
        focusedCar: null,
        trackId: null,
        trackName: null,
        trackNameKey: null,
        raceName: null,
        raceNameKey: null,
        country: null,
        countryKey: null,
        trackTemp: null,
        airTemp: null,
        wetness: null,
        playerTeamId: null,
    };
    const session = Object.assign({}, initialSession);
    let cars = [];
    let carsFrom = null;
    let player = [];
    let fastestOpen = false;
    const drivers = new Map();
    const teams = new Map();

    function setStageNames(gameTypes) {
        const e = gameTypes && gameTypes.EWeekendStage;
        stageNames = e && typeof e === "object" ? e : null;
    }

    function setTeamImage(fn) {
        teamImage = typeof fn === "function" ? fn : null;
    }

    // The #RRGGBB an addon's record gives a team now, or null.
    function setTeamColour(fn) {
        ownColour = typeof fn === "function" ? fn : () => null;
    }

    function setText(fn) {
        if (typeof fn === "function")
            textOf = fn;
    }

    function texts() {
        const state = { ok: true };
        const t = (raw) => {
            const r = textOf(raw);
            if (!r.ok)
                state.ok = false;
            return r.value;
        };
        return { t, state };
    }

    function stageName(stage) {
        if (stage === null || stage === undefined)
            return null;
        if (stageNames && typeof stageNames[stage] === "string")
            return stageNames[stage];
        return String(stage);
    }

    function kindOf(name) {
        return name && Object.prototype.hasOwnProperty.call(KINDS, name) ? KINDS[name] : null;
    }

    function truthy(v) {
        return v === true || v === 1;
    }

    function num(v) {
        return typeof v === "number" && isFinite(v) ? v : null;
    }

    function time(v) {
        const n = num(v);
        return n !== null && n > 0 ? n : null;
    }

    function str(v) {
        return typeof v === "string" && v !== "" ? v : null;
    }

    function flagOf(type, sector) {
        return Object.freeze({ type, name: FLAGS[type] || String(type), sector: sector === undefined ? null : sector });
    }

    function driver(id) {
        if (id === null || id === undefined)
            return null;
        const key = String(id);
        let d = drivers.get(key);
        if (d)
            return d;
        const v = data.getMany(["DriverData", key], DRIVER_PROPS);
        if (v.driverLastName === undefined && v.driverFullName === undefined)
            return null;
        const staffId = num(v.staffID);
        const number = staffId !== null ? num(data.get(["Staff", String(staffId)], "driverNumber", null)) : null;
        const { t, state } = texts();
        d = Object.freeze({
            id: Number(key),
            firstName: t(v.driverFirstName),
            lastName: t(v.driverLastName),
            fullName: t(v.driverFullName),
            code: t(v.driverCode),
            firstNameKey: str(v.driverFirstName),
            lastNameKey: str(v.driverLastName),
            fullNameKey: str(v.driverFullName),
            codeKey: str(v.driverCode),
            number,
            teamId: num(v.teamID),
            staffId,
        });
        if (state.ok)
            drivers.set(key, d);
        return d;
    }

    function team(id) {
        if (id === null || id === undefined)
            return null;
        const key = String(id);
        const own = ownColour(Number(key));
        let t = teams.get(key);
        if (t && (!own || t.colourHex === own))
            return t;
        const v = data.getMany(["Teams", "TeamsList", key], TEAM_PROPS);
        if (v.teamName === undefined)
            return null;
        const tid = Number(key);
        const logos = teamImage ? teamImage(tid) : {};
        const text = texts();
        t = Object.freeze({
            id: tid,
            name: text.t(v.teamName),
            nameKey: str(v.teamName),
            colour: "var(--team" + tid + ")",
            colourHex: own || colourHex(tid),
            className: "team" + tid,
            formula: num(v.formula),
            driverIds: Object.freeze([num(v.driver1ID), num(v.driver2ID)].filter((x) => x !== null)),
            logo: logos.medium || null,
            logoSmall: logos.small || null,
            logoLarge: logos.large || null,
        });
        if (text.state.ok)
            teams.set(key, t);
        return t;
    }

    function hexOf(rgb) {
        const m = /rgba?\(\s*(\d+)[,\s]+(\d+)[,\s]+(\d+)/.exec(String(rgb || ""));
        if (!m)
            return /^#[0-9a-f]{6}$/i.test(String(rgb || "").trim()) ? String(rgb).trim().toUpperCase() : null;
        return "#" + [m[1], m[2], m[3]].map((x) => ("0" + Math.min(255, Number(x)).toString(16)).slice(-2)).join("").toUpperCase();
    }

    function colourHex(tid) {
        let probe = null;
        try {
            probe = document.createElement("div");
            probe.style.color = "var(--team" + tid + ")";
            probe.style.position = "absolute";
            probe.style.opacity = "0";
            document.body.appendChild(probe);
            const hex = hexOf(window.getComputedStyle(probe).color);
            if (hex && hex !== "#000000")
                return hex;
        }
        catch (e) { }
        finally {
            if (probe && probe.parentNode)
                probe.parentNode.removeChild(probe);
        }
        return TEAM_HEX[tid] || null;
    }

    function readStandings(context, props) {
        const out = new Map();
        for (const key of data.children(context, { prop: "driverID", limit: MAX_CARS })) {
            const v = data.getMany(context.concat(String(key)), props);
            if (typeof v.driverID === "number")
                out.set(v.driverID, v);
        }
        return out;
    }

    function results() {
        const racing = session.kind === "race" || session.kind === "sprint" || (carsFrom && (carsFrom.kind === "race" || carsFrom.kind === "sprint"));
        if (!racing)
            return null;
        return { live: readStandings(["RaceSim", "DriverStandings"], STANDINGS_PROPS), post: readStandings(["RaceSim", "PostRace", "DriverStandings"], POST_PROPS) };
    }

    function scored(car, res) {
        const live = res && car.driverId !== null ? res.live.get(car.driverId) : null;
        const post = res && car.driverId !== null ? res.post.get(car.driverId) : null;
        const points = post && typeof post.pointGain === "number" ? post.pointGain : (live && typeof live.pointGain === "number" ? live.pointGain : null);
        const raceTime = post && typeof post.totalRaceTime === "number" && post.totalRaceTime > 0 ? post.totalRaceTime : null;
        return { points, raceTime };
    }

    function readCar(key) {
        const v = data.getMany(["RaceSim", "RaceStandings", key], CAR_PROPS);
        if (v.carID === undefined || v.carID === null)
            return null;
        const d = driver(v.driverID);
        const t = d ? team(d.teamId) : null;
        const finished = truthy(v.hasFinished);
        return {
            carId: num(v.carID),
            driverId: num(v.driverID),
            teamId: t ? t.id : (d ? d.teamId : null),
            driver: d,
            team: t,
            position: num(v.racePosition),
            startPosition: num(v.startingPosition),
            lap: num(v.lapCount),
            lapsBehind: num(v.lapsBehind),
            gap: num(v.timeDeltaFromLead),
            interval: null,
            lastLap: time(v.lastLapTime),
            bestLap: time(v.bestLapTime),
            sectors: [time(v.sector1Time), time(v.sector2Time), time(v.sector3Time)],
            sectorStates: [SECTOR_STATES[v.sector1State] || null, SECTOR_STATES[v.sector2State] || null, SECTOR_STATES[v.sector3State] || null],
            tyre: TYRES[v.tyresType] || null,
            tyreWear: num(v.tyreWearPercentage),
            tyreAge: null,
            stops: num(v.pitStopHadNum),
            inPit: truthy(v.inPits),
            inGarage: truthy(v.inGarage),
            penalty: num(v.penaltyTime),
            finished,
            status: STATUS[v.raceCompleteState] || (finished ? "finished" : "running"),
            outLap: typeof v.lapType === "number" ? (v.lapType & LAP_WARMUP) !== 0 : null,
            points: null,
            raceTime: null,
            isPlayer: truthy(v.isPlayer),
        };
    }

    const stints = new Map();

    function tyreAge(car) {
        if (car.carId === null || car.lap === null)
            return null;
        let stint = stints.get(car.carId);
        if (!stint) {
            const fromGrid = car.stops === 0 && (session.kind === "race" || session.kind === "sprint");
            stint = { start: fromGrid ? 0 : null, stops: null, tyre: null };
            stints.set(car.carId, stint);
        }
        if ((car.stops !== null && stint.stops !== null && car.stops !== stint.stops) ||
            (car.tyre !== null && stint.tyre !== null && car.tyre !== stint.tyre))
            stint.start = car.lap;
        if (car.stops !== null)
            stint.stops = car.stops;
        if (car.tyre !== null)
            stint.tyre = car.tyre;
        return stint.start === null ? null : Math.max(0, car.lap - stint.start);
    }

    function rescore(list, res) {
        let changed = false;
        const out = list.map((car) => {
            const s = scored(car, res);
            if (s.points === null)
                s.points = car.points;
            if (s.raceTime === null)
                s.raceTime = car.raceTime;
            if (s.points === car.points && s.raceTime === car.raceTime)
                return car;
            changed = true;
            return Object.freeze(Object.assign({}, car, s));
        });
        return changed ? out : list;
    }

    function readCars() {
        const keys = data.children(["RaceSim", "RaceStandings"], { prop: "carID", limit: MAX_CARS, sort: "carID" });
        const out = [];
        for (const key of keys) {
            const car = readCar(key);
            if (car)
                out.push(car);
        }
        out.sort((a, b) => (a.position === null ? 999 : a.position) - (b.position === null ? 999 : b.position));
        const res = results();
        for (let i = 0; i < out.length; ++i) {
            const car = out[i];
            car.tyreAge = tyreAge(car);
            Object.assign(car, scored(car, res));
            const ahead = out[i - 1];
            if (ahead && car.gap !== null && ahead.gap !== null && !car.lapsBehind && !ahead.lapsBehind)
                car.interval = car.gap - ahead.gap;
            Object.freeze(car.sectors);
            Object.freeze(car.sectorStates);
            Object.freeze(car);
        }
        return out;
    }

    function readPlayer() {
        const out = [];
        for (const name of ["PlayerCar1", "PlayerCar2"]) {
            const v = data.getMany(["RaceSim", name], PLAYER_PROPS);
            if (v.index === undefined && v.speed === undefined)
                continue;
            out.push(Object.freeze({
                index: num(v.index),
                position: num(v.racePos),
                lap: num(v.lapCount),
                speed: num(v.speed),
                gear: num(v.gear),
                rpm: num(v.RPM),
                drs: v.DRSState === undefined ? null : v.DRSState,
                ersMode: v.ersState === undefined ? null : v.ersState,
                ersCharge: num(v.ersCharge),
                ersDeploy: num(v.ersDeploy),
                battery: num(v.batteryPercentage),
                fuel: num(v.fuelPercentage),
                fuelLaps: num(v.lapsWithFuelLoad),
                distanceToPit: num(v.distanceToPit),
                finalLap: truthy(v.isFinalLapOfRace),
            }));
        }
        return out;
    }

    function readTrack() {
        const v = data.getMany(["Weekend", "TrackData"], ["trackID", "name", "raceName", "country"]);
        session.trackId = num(v.trackID);
        session.trackNameKey = str(v.name);
        session.raceNameKey = str(v.raceName);
        session.countryKey = str(v.country);
        session.trackName = textOf(v.name).value;
        session.raceName = textOf(v.raceName).value;
        session.country = textOf(v.country).value;
        session.weekendType = WEEKEND_TYPES[data.get(["Weekend"], "weekendType", null)] || null;
    }

    function setFlag(type, sector, emit) {
        const flag = Number(type) || 0;
        if (flag === session.flag.type && sector === session.flag.sector)
            return;
        const previous = session.flag;
        session.flag = flagOf(flag, sector);
        emit("flag", { type: flag, name: session.flag.name, sector: session.flag.sector, previous: previous.name });
    }

    function flagFrom(context, emit) {
        setFlag(data.get(context, "type", 0), data.get(context, "sector", null), emit);
    }

    function onStage(stage, emit) {
        const previous = session.stage;
        const previousName = session.stageName;
        const previousKind = session.kind;
        const wasWeekend = session.inWeekend;
        session.stage = stage;
        session.stageName = stageName(stage);
        session.labelKey = stage === null || stage === undefined ? null : "[WEEKEND_STAGE_" + stage + "]";
        session.acronymKey = stage === null || stage === undefined ? null : "[WEEKEND_STAGE_" + stage + "_ACRONYM]";
        session.label = textOf(session.labelKey).value;
        session.acronym = textOf(session.acronymKey).value;
        session.kind = kindOf(session.stageName);
        session.inWeekend = stage !== null;
        session.inSession = !!session.kind;
        if (session.inSession || !session.inWeekend) {
            session.fastestLap = null;
            fastestOpen = false;
            drivers.clear();
            teams.clear();
            stints.clear();
            cars = [];
            player = [];
            carsFrom = session.inSession ? Object.freeze({ stage, name: session.stageName, kind: session.kind }) : null;
        }
        if (session.inWeekend)
            readTrack();
        else
            Object.assign(session, initialSession);
        emit("stage", { stage, name: session.stageName, kind: session.kind, previous, previousName });
        if (previousKind)
            emit("session:end", { stage: previous, name: previousName, kind: previousKind });
        if (session.inWeekend && !wasWeekend)
            emit("weekend:start", { stage, name: session.stageName, trackId: session.trackId });
        if (!session.inWeekend && wasWeekend)
            emit("weekend:end", { stage: previous, name: previousName });
        if (session.kind)
            emit("session:start", { stage, name: session.stageName, kind: session.kind });
    }

    function compare(before, after, emit) {
        const onTrack = (car) => car && !car.inPit && !car.inGarage && !car.finished && car.status === "running";
        const old = new Map();
        for (const car of before)
            old.set(car.carId, car);
        for (const car of after) {
            const prev = old.get(car.carId);
            if (!prev)
                continue;
            if (car.lap !== null && prev.lap !== null && car.lap > prev.lap)
                emit("lap", { carId: car.carId, driverId: car.driverId, lap: car.lap, position: car.position, time: car.lastLap });
            if (car.inPit && !prev.inPit)
                emit("pit:in", { carId: car.carId, driverId: car.driverId, lap: car.lap });
            if (!car.inPit && prev.inPit)
                emit("pit:out", { carId: car.carId, driverId: car.driverId, lap: car.lap, tyre: car.tyre, stops: car.stops });
            if (car.status === "dnf" && prev.status !== "dnf")
                emit("retirement", { carId: car.carId, driverId: car.driverId, lap: car.lap });
            if (session.kind === "race" || session.kind === "sprint") {
                if (car.position !== null && prev.position !== null && car.position < prev.position && onTrack(car) && onTrack(prev)) {
                    const passed = after.filter((o) => {
                        const prior = old.get(o.carId);
                        return onTrack(o) && onTrack(prior) && o.position !== null && o.position > car.position &&
                            prior.position !== null && prior.position < prev.position;
                    });
                    for (const o of passed)
                        emit("overtake", { carId: car.carId, driverId: car.driverId, position: car.position, passedCarId: o.carId, passedDriverId: o.driverId });
                }
            }
        }
    }

    function poll(emit) {
        const stage = data.get(["Weekend"], "currentStage", null);
        if (stage !== session.stage)
            onStage(stage, emit);
        else if (session.inWeekend && session.trackId === null)
            readTrack();
        if (!session.inWeekend)
            return;
        const sim = data.getMany(["RaceSim"], SIM_PROPS);
        session.state = SESSION_STATES[sim.sessionState] || null;
        session.lap = num(sim.currentLap);
        session.totalLaps = num(sim.overallLaps);
        session.timeRemaining = num(sim.timeRemaining);
        session.raceTime = num(sim.raceTime);
        session.redFlag = (num(data.get(["RaceSim", "RedFlag"], "redFlagTime", 0)) || 0) > 0;
        session.cutoff = QUALIFYING.indexOf(session.kind) >= 0 ? num(data.get(["RaceSim", "Qualifying"], "cutOffPosition", null)) : null;
        session.sprint = session.kind === "sprint" || session.kind === "sprint-qualifying";
        session.paused = truthy(sim.isSimPaused);
        session.safetyCar = truthy(sim.safetyCarActive);
        session.vsc = truthy(sim.virtualSafetyCarActive);
        session.focusedCar = num(sim.focusedDriver);
        session.trackTemp = num(sim.trackTemp);
        session.airTemp = num(sim.ambientTemp);
        session.wetness = num(sim.waterOnTrack);
        session.playerTeamId = num(sim.playerTeamID);
        flagFrom(["RaceSim", "FlagState"], emit);
        if (!session.inSession) {
            if (cars.length && carsFrom)
                cars = rescore(cars, results());
            return;
        }
        const before = cars;
        cars = readCars();
        player = readPlayer();
        compare(before, cars, emit);
        const fastestDriver = num(sim.fastestLapDriverID);
        const fastestTime = time(sim.fastestLapTime);
        const prev = session.fastestLap;
        if (fastestDriver === null || fastestTime === null)
            fastestOpen = true;
        else if (!prev || prev.driverId !== fastestDriver || prev.time !== fastestTime) {
            const car = cars.find((c) => c.driverId === fastestDriver) || null;
            session.fastestLap = Object.freeze({ driverId: fastestDriver, carId: car ? car.carId : null, time: fastestTime, lap: car ? car.lap : null });
            if (prev || fastestOpen)
                emit("fastest-lap", { driverId: fastestDriver, carId: session.fastestLap.carId, time: fastestTime, lap: session.fastestLap.lap });
        }
    }

    function snapshot() {
        return Object.freeze(Object.assign({}, session));
    }

    function unique(list) {
        const out = [];
        for (const x of list) {
            if (x && out.indexOf(x) < 0)
                out.push(x);
        }
        return out;
    }

    function follow(carId) {
        if (!sender || !Number.isInteger(carId) || carId < 0)
            return false;
        try {
            return sender("SetCameraTarget", carId) !== false;
        }
        catch (e) {
            return false;
        }
    }

    const view = Object.freeze({
        get session() { return snapshot(); },
        get cars() { return cars.slice(); },
        get player() { return player.slice(); },
        get carsFrom() { return carsFrom; },
        get drivers() { return unique(cars.map((c) => c.driver)); },
        get teams() { return unique(cars.map((c) => c.team)); },
        car(carId) { return cars.find((c) => c.carId === carId) || null; },
        carOfDriver(driverId) { return cars.find((c) => c.driverId === driverId) || null; },
        leader() { return cars.find((c) => c.position === 1) || null; },
        driver,
        team,
        follow,
    });

    exports.TEAM_HEX = TEAM_HEX;
    exports.FLAGS = FLAGS;
    exports.KINDS = KINDS;
    exports.TYRES = TYRES;
    exports.view = view;
    exports.session = session;
    exports.poll = poll;
    exports.flagFrom = flagFrom;
    exports.setStageNames = setStageNames;
    exports.setTeamImage = setTeamImage;
    exports.setTeamColour = setTeamColour;
    exports.setText = setText;
    exports.setSender = (fn) => { sender = typeof fn === "function" ? fn : null; };
    exports.kindOf = kindOf;
});
