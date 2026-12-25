// The start a guest pressed on the set-up page before the host's career loaded: the load takes the page away, and the press
// with it. When the room asks, this presses the page's own start button once more, but only for the same session and with
// both cars as the player saw them, or as the player's confirmed orders say. Anything else goes back to the room, whose
// words on the button ask the player to press.
define(["./native", "./options"], function (Native, Options) {
    "use strict";

    var SETUP_PAGE = "project/modules/raceWeekend/PreSessionView";
    var SETUP = "PreSession";
    var LOOK_MS = 500;
    // The game fills in the page's data in the first moments of it: two looks this far apart have to say the same.
    var STEADY_MS = 1000;
    var LIMIT_MS = 10000;
    // A press that opens a question instead is not ours any more after that.
    var OWN_MS = 1500;
    var SAME = 0.005;
    var PARTS = { toe: "toe", camber: "camber", anti_roll: "antiRollBarsStiffness", front_wing: "frontWingAngle", rear_wing: "rearWingAngle" };

    function number(v) {
        return typeof v === "number" && isFinite(v);
    }

    function near(a, b) {
        return number(a) && number(b) && Math.abs(a - b) < SAME;
    }

    function wearOf(data, car, set) {
        return data.get(["Weekend", "TyreSets", String(car), String(set)], "wear", null);
    }

    // What the page shows of the player's two cars.
    function cars(data) {
        return [1, 2].map(function (n) {
            var at = ["RaceSim", "PlayerCar" + n];
            var car = data.get(at, "index", null);
            var set = data.get(["Weekend", "TyreSets", String(car)], "activeTyreSet", null);
            var parts = {};
            Object.keys(PARTS).forEach(function (k) { parts[k] = data.get(at.concat(["CarSetup", "CurrentCarSetup"]), PARTS[k], null); });
            return { car: car, driver: data.get(at, "driverIndex", null), set: set, wear: wearOf(data, car, set), parts: parts };
        });
    }

    function readable(c) {
        return !!c && [c.car, c.driver, c.set, c.wear].every(number) && c.set >= 0 && !!c.parts && Object.keys(PARTS).every(function (k) { return number(c.parts[k]); });
    }

    // The set-up and the tyre set the player's orders give a car, null for none. They come in the order they were given.
    function given(set, car) {
        var out = { parts: null, tyres: null };
        (Array.isArray(set) ? set : []).forEach(function (o) {
            var args = (o && o.car === car && o.args) || {};
            if (!o || o.car !== car)
                return;
            if (o.command === "car_setup")
                out.parts = args;
            if (o.command === "tyre_select")
                out.tyres = args.value;
            else if (o.command === "car_setup" && args.start_tyre !== false)
                out.tyres = args.tyre;
        });
        return out;
    }

    // Why the cars of now are not surely the ones of `was`, or null. What an order sets has to be what was shown.
    function differs(was, now, set, wear) {
        if (!Array.isArray(was) || was.length !== 2 || !was.every(readable) || !now.every(readable))
            return "unread";
        var own = now.map(function (c) { return c.car; });
        if ((Array.isArray(set) ? set : []).some(function (o) { return !o || own.indexOf(o.car) < 0; }))
            return "unread";
        for (var i = 0; i < 2; i++) {
            var before = was[i];
            var car = now[i];
            if (before.car !== car.car || before.driver !== car.driver)
                return "cars";
            var orders = given(set, car.car);
            var parts = orders.parts || car.parts;
            if (!Object.keys(PARTS).every(function (k) { return near(before.parts[k], parts[k]); }) || before.set !== (orders.tyres === null ? car.set : orders.tyres) ||
                !near(before.wear, wear(car.car, before.set)))
                return "cars";
        }
        return null;
    }

    function mount(std, _store, act) {
        var data = std.game && std.game.data;
        if (!std.screen || std.screen.view !== "RaceWeekend" || !data || !std.gate || !act || typeof act.again !== "function")
            return function () { };
        var gone = false;
        var native = Native.create(std);
        var screen = "";
        var setup = null;
        var job = null;
        var timer = null;
        // Until when the next press the gate reports is this module's own.
        var own = 0;
        var ownTimer = null;

        function end() {
            clearTimeout(timer);
            timer = null;
            job = null;
        }

        function refuse(why) {
            end();
            if (std.log && std.log.info)
                std.log.info("again: the start is not pressed again: " + why);
            act.notAgain({ why: why });
        }

        function ready(stage) {
            return screen === SETUP && !!setup && typeof setup.onAdvanceNext === "function" && !(setup.state && setup.state.disableContinueButton) && !(std.menu && std.menu.isOpen) &&
                std.gate.held === true && !Options.model.asks() && Options.model.complete(data, stage) && !(std.gate.needs && (std.gate.needs() || []).length);
        }

        function problem() {
            var stage = data.get(["Weekend"], "currentStage", null);
            if (stage !== job.stage)
                return number(stage) ? "session" : "unread";
            if (!ready(stage))
                return "unread";
            return differs(job.cars, cars(data), job.set, function (car, set) { return wearOf(data, car, set); });
        }

        function look() {
            timer = null;
            if (gone || !job)
                return;
            if (std.gate.kept)
                return end();
            var now = Date.now();
            if (screen === SETUP)
                job.there = true;
            else if (job.there)
                return refuse("left");
            var why = problem();
            if (why)
                job.good = 0;
            else if (!job.good)
                job.good = now;
            else if (now - job.good >= STEADY_MS)
                return press();
            if (now - job.since >= LIMIT_MS)
                return refuse(why || "unread");
            timer = setTimeout(look, LOOK_MS);
        }

        function press() {
            end();
            own = Date.now() + OWN_MS;
            if (std.log && std.log.info)
                std.log.info("again: the start from before the load is pressed again");
            ownTimer = setTimeout(function () {
                ownTimer = null;
                if (own)
                    refuse("unread");
                own = 0;
            }, OWN_MS);
            // What the game's own start button does.
            setup.onAdvanceNext();
        }

        var undo = act.again({
            ask: function (d) {
                if (gone || job || own || std.gate.kept || !d)
                    return;
                job = { stage: d.session_type, cars: d.cars, set: d.set, since: Date.now(), good: 0, there: false };
                look();
            },
            drop: end,
            // What the room hears with a start the gate keeps.
            seen: function () {
                var mine = own > Date.now();
                own = 0;
                return mine ? { cars: cars(data), again: true } : { cars: cars(data) };
            }
        });
        native.wrap(SETUP_PAGE, "PreSessionView", {
            inner: true,
            when: function (_props, self) {
                setup = self;
                return false;
            },
            render: function (tree) { return tree; }
        });
        native.watchScreen(function (at) {
            screen = at.name;
            if (screen !== SETUP)
                setup = null;
        });

        return function () {
            if (gone)
                return;
            gone = true;
            end();
            clearTimeout(ownTimer);
            if (undo)
                undo();
            native.remove();
        };
    }

    return { id: "again", model: { cars: cars, differs: differs }, mount: mount };
});
