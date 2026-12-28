// A part a guest puts on a car inside the weekend: the host's game races the cars with the parts of its own career, and no order
// carries one. While such a part is on a car, the set-up page and the warehouse say so.
define(["./native", "./kit"], function (Native, Kit) {
    "use strict";

    var WORDS = "common/core/Localisation";
    var PAGES = /^(PreSession$|Warehouse)/;
    var TYPES = ["Engine", "ERS", "Gearbox", "Body", "FrontWing", "RearWing", "SidePods", "Floor", "Suspension"];
    var CARS = [1, 2];
    var KEY = "[F1M_PART_STAYS]";
    var STAYS = "Parts you change now stay in your game only, not in the race.";
    var LOOK_MS = 1000;
    var LOADS = ["loading", "coming"];

    // Whether this player's cars race in another player's game this weekend, and no career is on its way here.
    function guestOf(state) {
        var live = state && state.live;
        var me = live ? (live.members || []).filter(function (m) { return m && m.id === live.me; })[0] : null;
        return !!(live && live.race && !live.not_live && !live.host_left && me && !me.host && !me.spectator && LOADS.indexOf(me.career) < 0);
    }

    // The game's -1 is a slot without a part.
    function itemOf(value) {
        return typeof value === "number" && value >= 0 ? value : null;
    }

    // The parts on both cars: [{ missing, items }], or null while the game doesn't say.
    function fitted(data) {
        var out = CARS.map(function (n) {
            return {
                missing: data.get(["Parts"], "missingPartsCar" + n, null),
                items: TYPES.map(function (_name, type) { return itemOf(data.get(["Parts", "Types", String(type)], "installedOnCar" + n + "Item", null)); })
            };
        });
        return out.every(function (c) { return typeof c.missing === "boolean"; }) ? out : null;
    }

    // Holds the parts this player put on: compared with how the set-up page or the warehouse of a session first showed the cars, and kept from
    // then on until the car has the old part again.
    function createWatch() {
        var stage = null;
        var before = null;
        var first = null;
        var mine = {};

        // What the game does by itself from here on is where the next comparison starts.
        function pause() {
            before = first = null;
        }

        function changed(now) {
            return Object.keys(mine).sort().map(function (k) { return mine[k]; }).filter(function (p) {
                return !now || now[p.car - 1].items[p.type] !== null;
            });
        }

        return {
            pause: pause,
            forget: function () {
                pause();
                mine = {};
            },
            // `at`: { stage, page }, page while one of the two is open. The parts this player put on: [{ car, type }].
            look: function (at, now) {
                if (at.stage !== stage) {
                    stage = at.stage;
                    pause();
                }
                if (!now)
                    return changed();
                Object.keys(mine).forEach(function (k) {
                    var p = mine[k];
                    if (now[p.car - 1].items[p.type] !== p.was)
                        return;
                    if (before)
                        before[p.car - 1].items[p.type] = p.was;
                    delete mine[k];
                });
                if (!before) {
                    // The game fills the page in its first moments: two looks have to say the same.
                    var seen = at.page ? JSON.stringify(now) : null;
                    if (seen !== null && seen === first)
                        before = now;
                    first = seen;
                    return changed(now);
                }
                now.forEach(function (c, i) {
                    c.items.forEach(function (item, type) {
                        // Empty with nothing missing: the game had not filled it in yet.
                        if (before[i].items[type] === null && !before[i].missing)
                            before[i].items[type] = item;
                        var k = (i + 1) + ":" + type;
                        if (!mine[k] && item !== null && item !== before[i].items[type])
                            mine[k] = { car: i + 1, type: type, was: before[i].items[type] };
                    });
                });
                return changed(now);
            }
        };
    }

    function mount(std, store) {
        var data = std.game && std.game.data;
        if (!std.screen || std.screen.view !== "RaceWeekend" || !data || typeof data.get !== "function" || typeof std.game.require !== "function"
            || !std.ui || typeof std.ui.mount !== "function")
            return function () { };
        var gone = false;
        var native = Native.create(std);
        var release = Kit.use(std);
        var sheet = typeof std.css === "function" ? std.css("mp/parts.css") : null;
        var watch = createWatch();
        var words = null;
        var screen = "";
        var timer = null;
        var ui = null;
        var drawn = "null";
        var parts = [];
        var logged = "";

        // A key the game has no text for comes back as it is.
        function text(key) {
            if (typeof key !== "string" || key.indexOf("[") < 0)
                return typeof key === "string" ? key : "";
            var said = words ? words.translate(key) : null;
            return typeof said === "string" && said.indexOf(key.slice(1, -1)) < 0 ? said : "";
        }

        function driver(n) {
            var id = data.get(["RaceSim", "PlayerCar" + n], "driverIndex", null);
            return id === null ? "" : text(data.get(["DriverData", String(id)], "driverLastName", ""));
        }

        function partName(type) {
            return text("[Part_Type_" + TYPES[type] + "]") || TYPES[type].replace(/([a-z])([A-Z])/g, "$1 $2");
        }

        function Warning(props) {
            return Kit.h("div", { className: "f1m-parts" }, props.lines.map(function (line, i) {
                return Kit.h("div", { key: i, className: "f1m-parts-line" }, Kit.h(Kit.Text, null, line));
            }));
        }

        // One line for each car with such a part, then what that means.
        function lines() {
            var cars = CARS.map(function (n) {
                var names = parts.filter(function (p) { return p.car === n; }).map(function (p) { return partName(p.type); });
                var who = names.length ? driver(n) : "";
                return names.length ? (who ? who + ": " : "") + names.join(", ") : null;
            }).filter(Boolean);
            return cars.concat(text(KEY) || STAYS);
        }

        function draw() {
            var up = !gone && parts.length && PAGES.test(screen) && !inSession() && guestOf(store.get());
            var next = up ? { lines: lines() } : null;
            var said = JSON.stringify(next);
            if (said === drawn)
                return;
            drawn = said;
            if (ui && next)
                ui.update(next);
            else if (next)
                ui = std.ui.mount("raceweekend", Warning, next, { live: false });
            else if (ui) {
                ui.remove();
                ui = null;
            }
        }

        function inSession() {
            return !!(std.race && std.race.session && std.race.session.inSession);
        }

        function look() {
            timer = null;
            if (gone)
                return;
            var state = store.get();
            var me = state && state.live && (state.live.members || []).filter(function (m) { return m && m.id === state.live.me; })[0];
            // A career of the room on its way here takes the place of whatever this game has on its cars.
            if (me && LOADS.indexOf(me.career) >= 0) {
                watch.forget();
                parts = [];
            }
            else if (inSession() || !guestOf(state))
                watch.pause();
            else {
                parts = watch.look({ stage: data.get(["Weekend"], "currentStage", null), page: PAGES.test(screen) }, fitted(data));
                var all = parts.map(function (p) { return "car " + p.car + " " + TYPES[p.type]; }).join(", ");
                if (all && all !== logged)
                    std.log.info("parts: the host's game does not get these part changes: " + all);
                logged = all;
            }
            draw();
            timer = setTimeout(look, LOOK_MS);
        }

        native.watchScreen(function (at) {
            screen = at.name;
            draw();
        });
        std.game.require(WORDS).then(function (m) {
            words = m && typeof m.translate === "function" ? m : null;
        }, function () { return null; });
        look();

        return function () {
            gone = true;
            clearTimeout(timer);
            draw();
            if (sheet && typeof sheet.remove === "function")
                sheet.remove();
            release();
            native.remove();
        };
    }

    return { id: "parts", mount: mount, model: { guestOf: guestOf, fitted: fitted, createWatch: createWatch, KEY: KEY, STAYS: STAYS } };
});
