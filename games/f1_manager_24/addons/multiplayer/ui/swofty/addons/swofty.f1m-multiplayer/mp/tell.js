// What a player must hear in the race weekend, told by the game's own toast: that their stops are theirs to order, and what the
// stewards decided about their own cars. One queue for every screen that uses toasts there, so they never pile up.
define([], function () {
    "use strict";

    var SERVICE = "project/utils/NotificationsService";
    var SHOW_MS = 6000;
    var GAP_MS = 1200;
    // Nothing of ours over the start and the first seconds of a session.
    var QUIET_MS = 10000;
    var KEPT = 6;
    var YELLOW = 0;
    var NO_STOP_ORDERED = 0;

    function list(v) {
        return Array.isArray(v) ? v : [];
    }

    function whole(v) {
        var n = typeof v === "string" && v !== "" ? Number(v) : v;
        return typeof n === "number" && isFinite(n) ? n : null;
    }

    function sessionOf(race) {
        var s = race && race.session;
        return s && s.inSession ? s : null;
    }

    // The player's own cars: [{ car, staff, name, lap }].
    function ownCars(race) {
        return list(race && race.cars).filter(function (c) { return c && c.isPlayer; }).map(function (c) {
            var d = c.driver || {};
            return { car: c.carId, staff: d.staffId === undefined ? null : d.staffId, name: String(d.lastName || d.fullName || d.code || "Your car"), lap: whole(c.lap), done: !!(c.finished || c.inPit) };
        });
    }

    // Only a guest's cars wait for each order: the host's game drives the host's own by their plan.
    function racesForMe(state) {
        var live = state && state.live;
        var me = live ? list(live.members).filter(function (m) { return m.id === live.me; })[0] : null;
        return !!(live && live.race && me && !me.host && !me.spectator);
    }

    // The lap of the car's next planned stop, or null after the last one.
    function plannedStop(data, car) {
        var at = ["RaceSim", "CarStrategies", String(car)];
        var chosen = whole(data.get(at, "currentSelectedStrategy", null));
        if (chosen === null)
            return null;
        var plan = at.concat(String(chosen), "Current");
        var stint = whole(data.get(plan, "currentStint", null));
        var stints = whole(data.get(plan, "stintCount", null));
        if (stint === null || stints === null || stint >= stints - 1)
            return null;
        var lap = whole(data.get(plan.concat("Stints", String(stint)), "pitLap", null));
        return lap !== null && lap > 0 ? lap : null;
    }

    // Whether the player has already called this car in. Unknown counts as ordered: better no word than a wrong one.
    function stopOrdered(data, car) {
        for (var n = 1; n <= 2; n++) {
            var at = ["RaceSim", "PlayerCar" + n];
            if (whole(data.get(at, "index", null)) === car)
                return whole(data.get(at.concat("CarInteraction"), "pitStopState", null)) !== NO_STOP_ORDERED;
        }
        return true;
    }

    function places(n) {
        return n + (n === 1 ? " place" : " places");
    }

    // The one line about a decision on one of these cars, or null when it is about someone else's.
    function decisionText(body, cars) {
        if (!body)
            return null;
        var byDriver = body.driver !== undefined && body.driver !== null;
        var car = cars.filter(function (c) { return byDriver ? c.staff === body.driver : c.car === body.car; })[0];
        var said = {
            none: "no further action",
            warning: "warning",
            time_penalty: (body.seconds || 0) + " second penalty",
            drive_through: "drive-through penalty",
            stop_go: "stop-go penalty",
            position_drop: "grid drop, " + places(body.grid_places || 0),
            lap_deleted: "lap" + (body.lap ? " " + body.lap : "") + " deleted",
            disqualified: "disqualified"
        }[body.decision];
        return car && said ? car.name + ": " + said : null;
    }

    var current = null;

    // For the other screens. args are those of the game's show(); still() says whether it is worth showing when its turn comes.
    function say(args, still) {
        return !!current && current(args, still);
    }

    function mount(std, store) {
        if (!std.screen || std.screen.view !== "RaceWeekend" || !std.game || typeof std.game.require !== "function")
            return function () { };
        var data = std.game.data;
        var service = null;
        var gone = false;
        var queue = [];
        var freeAt = 0;
        var session = null;
        var quietUntil = 0;
        var cars = [];
        var told = {};
        var undo = [];

        function quiet(now) {
            var s = sessionOf(std.race);
            var id = s ? String(s.stage) : null;
            if (id !== session) {
                session = id;
                told = {};
                quietUntil = id === null ? 0 : now + QUIET_MS;
            }
            if (!s)
                return false;
            // The seconds count from the lights, not from the wait on the grid.
            if (s.state === "waiting-for-lights")
                quietUntil = now + QUIET_MS;
            return now < quietUntil;
        }

        function pump() {
            var now = Date.now();
            if (gone || !service || quiet(now) || now < freeAt)
                return;
            while (queue.length) {
                var next = queue.shift();
                if (next.still && !next.still())
                    continue;
                freeAt = now + SHOW_MS + GAP_MS;
                try {
                    service.show.apply(service, next.args);
                }
                catch (e) {
                    service = null;
                    queue = [];
                    std.log.warn("room toasts: the game's toast failed", e);
                }
                return;
            }
        }

        function add(args, still) {
            if (gone || !service)
                return false;
            queue = queue.concat([{ args: args, still: still || null }]).slice(-KEPT);
            pump();
            return true;
        }

        function toast(title, text, icon, still) {
            add([title, YELLOW, "img/icons/" + icon + ".svg", undefined, { description: text }, { duration: SHOW_MS }], still);
        }

        function once(key) {
            if (told[key])
                return false;
            told[key] = true;
            return true;
        }

        function stops() {
            var s = sessionOf(std.race);
            if (!s || s.kind !== "race" || s.state !== "active" || !racesForMe(store.get()))
                return;
            if (once("stops"))
                toast("Order your pit stops", "Your cars don't make their planned stops by themselves.", "timer");
            if (!data || typeof data.get !== "function")
                return;
            cars.forEach(function (c) {
                var lap = c.done || c.lap === null ? null : plannedStop(data, c.car);
                if (lap === null || c.lap < lap || stopOrdered(data, c.car) || !once("stop-" + c.car + "-" + lap))
                    return;
                toast(c.name + " is due to stop", "No stop is ordered yet. Order it now.", "timer", function () {
                    return !stopOrdered(data, c.car) && plannedStop(data, c.car) === lap;
                });
            });
        }

        function look() {
            var own = ownCars(std.race);
            if (own.length)
                cars = own;
            pump();
            if (service && !quiet(Date.now()))
                stops();
        }

        std.game.require(SERVICE).then(function (m) {
            if (gone || !m || typeof m.show !== "function")
                return;
            service = m;
            look();
        }, function () { return null; });
        var polled = std.events.on("poll", look);
        undo.push(function () { polled.remove(); });
        if (store.on)
            undo.push(store.on("topic", function (t, info) {
                if (!t || t.topic !== "racecontrol.decision" || (info && info.old))
                    return;
                var own = ownCars(std.race);
                var text = decisionText(t.body, own.length ? own : cars);
                if (text)
                    toast("Stewards' decision", text, "penalty");
            }));
        current = add;

        return function () {
            gone = true;
            queue = [];
            if (current === add)
                current = null;
            undo.forEach(function (f) { f(); });
        };
    }

    return { id: "tell", say: say, mount: mount, model: { ownCars: ownCars, racesForMe: racesForMe, plannedStop: plannedStop, stopOrdered: stopOrdered, decisionText: decisionText } };
});
