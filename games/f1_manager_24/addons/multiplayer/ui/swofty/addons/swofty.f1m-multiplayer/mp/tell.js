// What a player must hear in the race weekend, told by the game's own toast: that their stops are theirs to order, and what the
// stewards decided about their own cars. One queue for every screen that uses toasts there, so they never pile up.
define(["./place", "./note"], function (Place, Note) {
    "use strict";

    var SERVICE = "project/utils/NotificationsService";
    var SHOW_MS = 6000;
    var GAP_MS = 1200;
    // Nothing of ours over the start and the first seconds of a session.
    var QUIET_MS = 10000;
    var KEPT = 6;
    // Module race tells every decision in the game's race control banner.
    var banner = false;
    var YELLOW = 0;
    var NO_STOP_ORDERED = 0;
    // Tyre wear, in percent, that no drive through the pit lane explains: another set is on the car.
    var OTHER_SET = 2;
    // An order that goes away without a stop was withdrawn. The car may still show up in the pit lane a moment later, and
    // after a longer gap nobody knows.
    var GONE_MS = 3000;
    // The game shows a refused order for some seconds more.
    var REFUSED_MS = 15000;
    var STOP_REFUSED = /^The host's game refused your pit_request order: ([\s\S]*)$/;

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

    // The player's own cars: [{ car, staff, name, lap, done, inPit, tyre, wear }].
    function ownCars(race) {
        return list(race && race.cars).filter(function (c) { return c && c.isPlayer; }).map(function (c) {
            var d = c.driver || {};
            return { car: c.carId, staff: d.staffId === undefined ? null : d.staffId, name: String(d.lastName || d.fullName || d.code || "Your car"), lap: whole(c.lap), done: !!(c.finished || c.inPit || c.status === "dnf"),
                inPit: !!c.inPit, tyre: c.tyre || null, wear: whole(c.tyreWear) };
        });
    }

    // Only a guest's cars wait for each order: the host's game drives the host's own by their plan.
    function racesForMe(state) {
        var live = state && state.live;
        var me = live ? list(live.members).filter(function (m) { return m.id === live.me; })[0] : null;
        return !!(live && live.race && me && !me.host && !me.spectator);
    }

    // Counts each car's stops from what the host's race shows: into the pit lane on one set of tyres and out on another. The
    // game's own count of them stands still on a guest, whose sim doesn't run.
    function createStops() {
        var known = {};

        function look(cars) {
            cars.forEach(function (c) {
                var k = known[c.car];
                if (!k)
                    k = known[c.car] = { made: 0, from: c.lap !== null && c.lap > 1 ? c.lap : 0, on: null };
                if (c.inPit)
                    return void (k.pit = true);
                if (k.pit && k.on && ((c.tyre && k.on.tyre && c.tyre !== k.on.tyre) ||
                    (c.wear !== null && k.on.wear !== null && Math.abs(c.wear - k.on.wear) > OTHER_SET)))
                    k.made += 1;
                k.pit = false;
                k.on = { tyre: c.tyre, wear: c.wear };
            });
        }

        return {
            look: look,
            // { made, from }: stops seen, and the lap the car was first seen on when the race was already on.
            of: function (car) { return known[car] || { made: 0, from: 0 }; }
        };
    }

    // The lap of the car's next planned stop, or null after the last one. seen is what createStops() knows of the car: stops
    // planned for before it was first seen count as made.
    function plannedStop(data, car, seen) {
        var at = ["RaceSim", "CarStrategies", String(car)];
        var chosen = whole(data.get(at, "currentSelectedStrategy", null));
        if (chosen === null)
            return null;
        var plan = at.concat(String(chosen), "Current");
        var stint = whole(data.get(plan, "currentStint", null));
        var stints = whole(data.get(plan, "stintCount", null));
        if (stint === null || stints === null)
            return null;
        function lapOf(n) {
            return whole(data.get(plan.concat("Stints", String(n)), "pitLap", null));
        }
        var before = 0;
        while (seen && before < stints - 1 && lapOf(before) !== null && lapOf(before) < seen.from)
            before += 1;
        stint = Math.max(stint, before + (seen ? seen.made : 0));
        if (stint >= stints - 1)
            return null;
        var lap = lapOf(stint);
        return lap !== null && lap > 0 ? lap : null;
    }

    // The game's state of the order that calls this car in, or null when it can't be read.
    function orderState(data, car) {
        for (var n = 1; n <= 2; n++) {
            var at = ["RaceSim", "PlayerCar" + n];
            if (whole(data.get(at, "index", null)) === car)
                return whole(data.get(at.concat("CarInteraction"), "pitStopState", null));
        }
        return null;
    }

    // Whether the player has already called this car in. Unknown counts as ordered: better no word than a wrong one.
    function stopOrdered(data, car) {
        return orderState(data, car) !== NO_STOP_ORDERED;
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
        var ended = false;
        var queue = [];
        var freeAt = 0;
        var session = null;
        var quietUntil = 0;
        var cars = [];
        var told = {};
        var made = createStops();
        // By car, the planned stop its order was taken for: { lap, on, pit }, when the order was last there and whether the
        // car has been in the pit lane since. An order can outlast its stop and is not one for the next.
        var called = {};
        // By car, when the host's game last refused to call it in.
        var refused = {};
        // By car, the lap on which its order was withdrawn: no word before the next one.
        var held = {};
        var known = {};
        var undo = [];

        function quiet(now) {
            var s = sessionOf(std.race);
            var id = s ? String(s.stage) : null;
            if (id !== session) {
                session = id;
                told = {};
                made = createStops();
                called = {};
                refused = {};
                held = {};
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
            if (ended || !service || quiet(now) || now < freeAt || Place.taken() || Place.lineOnPage() || Place.opened())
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
            if (ended || !service)
                return false;
            queue = queue.concat([{ args: args, still: still || null }]).slice(-KEPT);
            pump();
            return true;
        }

        function toast(title, text, icon, still) {
            add([Note.title(title), YELLOW, "img/icons/" + icon + ".svg", undefined, Note.description(std, Note.clip(title, text)), { duration: SHOW_MS }], still);
        }

        function once(key) {
            if (told[key])
                return false;
            told[key] = true;
            return true;
        }

        // The host's refusals since the last look, from the room's notices or from its list of orders.
        function refusals(own, first) {
            var state = store.get() || {};
            var cars = [];
            function take(key, car) {
                if (known[key])
                    return;
                known[key] = true;
                if (!first)
                    cars = cars.concat(own.filter(function (c) { return car === null || c.car === car; }));
            }
            list(state.notices).forEach(function (n) {
                var m = n && n.kind === "order_refused" ? STOP_REFUSED.exec(String(n.text || "")) : null;
                var car = m && /\bcar (\d+)\b/.exec(m[1]);
                if (m)
                    take("n" + n.id, car ? Number(car[1]) : null);
            });
            list(state.live && state.live.race && state.live.race.orders).forEach(function (o) {
                if (o && o.command === "pit_request" && o.state === "refused")
                    take("o" + o.car + "-" + o.pressed_at, o.car);
            });
            cars.forEach(function (c) { refused[c.car] = Date.now(); });
        }

        // A planned stop that was ordered is not told again, also when the stop itself goes unseen. Only an order that came to
        // nothing brings it back: at once when it was refused, on the planned lap or the next one when it was withdrawn.
        function orders(own) {
            if (!data || typeof data.get !== "function")
                return;
            var now = Date.now();
            own.forEach(function (c) {
                var state = orderState(data, c.car);
                var was = called[c.car];
                if (was && c.inPit)
                    was.pit = true;
                if (state === null)
                    return;
                if (state === NO_STOP_ORDERED) {
                    if (was)
                        gone(c, was, now);
                    return;
                }
                delete held[c.car];
                if (was)
                    return void (was.on = now);
                var lap = plannedStop(data, c.car, made.of(c.car));
                if (lap === null)
                    return;
                called[c.car] = { lap: lap, on: now, pit: c.inPit };
                told[reminder(c.car, lap, true)] = told[reminder(c.car, lap, false)] = true;
            });
        }

        function gone(c, was, now) {
            var no = refused[c.car] !== undefined && now - refused[c.car] <= REFUSED_MS;
            var since = now - was.on;
            if (was.pit || since > 2 * GONE_MS)
                delete called[c.car];
            else if (no) {
                delete called[c.car];
                delete refused[c.car];
                told[reminder(c.car, was.lap, true)] = told[reminder(c.car, was.lap, false)] = false;
            }
            else if (since >= GONE_MS) {
                delete called[c.car];
                told[reminder(c.car, was.lap, false)] = false;
                if (c.lap !== null && c.lap >= was.lap)
                    held[c.car] = c.lap;
            }
        }

        function reminder(car, lap, early) {
            return "stop-" + car + "-" + lap + (early ? "-early" : "");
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
                var lap = c.done || c.lap === null ? null : plannedStop(data, c.car, made.of(c.car));
                if (lap === null || c.lap < 1 || c.lap < lap - 1 || held[c.car] === c.lap || stopOrdered(data, c.car))
                    return;
                var early = c.lap < lap;
                if (!once(reminder(c.car, lap, early)))
                    return;
                toast(Note.about(c.name, early ? " is due to stop next lap" : " is due to stop"), "No stop is ordered yet. Order it now.", "timer", function () {
                    var now = cars.filter(function (o) { return o.car === c.car; })[0];
                    return !!now && !now.done && (!early || now.lap < lap) && !stopOrdered(data, c.car) && plannedStop(data, c.car, made.of(c.car)) === lap;
                });
            });
        }

        function look() {
            var own = ownCars(std.race);
            if (own.length)
                cars = own;
            pump();
            if (own.length && sessionOf(std.race)) {
                refusals(own);
                orders(own);
                made.look(own);
            }
            if (service && !quiet(Date.now()))
                stops();
        }

        std.game.require(SERVICE).then(function (m) {
            if (ended || !m || typeof m.show !== "function")
                return;
            service = m;
            look();
        }, function () { return null; });
        refusals([], true);
        var polled = std.events.on("poll", look);
        undo.push(function () { polled.remove(); });
        if (store.on)
            undo.push(store.on("topic", function (t, info) {
                if (!t || t.topic !== "racecontrol.decision" || banner || (info && info.old))
                    return;
                var own = ownCars(std.race);
                var text = decisionText(t.body, own.length ? own : cars);
                if (text)
                    toast("Stewards' decision", text, "penalty");
            }));
        current = add;

        return function () {
            ended = true;
            queue = [];
            if (current === add)
                current = null;
            undo.forEach(function (f) { f(); });
        };
    }

    return { id: "tell", say: say, bannerSays: function (on) { banner = !!on; }, mount: mount, model: { ownCars: ownCars, racesForMe: racesForMe, createStops: createStops, plannedStop: plannedStop, stopOrdered: stopOrdered, decisionText: decisionText } };
});
