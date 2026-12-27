// A part a guest puts on a car on the set-up page: the host's game races the cars with the parts of its own career, and no order
// carries one. The page names each such part once, before the start.
define(["./native", "./note", "./tell"], function (Native, Note, Tell) {
    "use strict";

    var WORDS = "common/core/Localisation";
    var SETUP = "PreSession";
    var TYPES = ["Engine", "ERS", "Gearbox", "Body", "FrontWing", "RearWing", "SidePods", "Floor", "Suspension"];
    var CARS = [1, 2];
    var KEY = "[F1M_PART_STAYS]";
    var STAYS = "Only in your game, not in the race.";
    var ICON = "img/icons/wrench.svg";
    var YELLOW = 0;
    var SHOW_MS = 6000;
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

    // Compares the cars with how the set-up page of a session first showed them.
    function createWatch() {
        var stage = null;
        var before = null;
        var first = null;
        var told = {};

        function forget() {
            before = first = null;
            told = {};
        }

        function key(n, type) {
            return n + ":" + type;
        }

        return {
            forget: forget,
            // `at`: { stage, setup }, setup while its page is open. The parts of now that are new: [{ car, type, item }].
            look: function (at, now) {
                if (at.stage !== stage) {
                    stage = at.stage;
                    forget();
                }
                if (!now)
                    return [];
                if (!before) {
                    // The game fills the page in its first moments: two looks have to say the same.
                    var seen = at.setup ? JSON.stringify(now) : null;
                    if (seen !== null && seen === first)
                        before = now;
                    first = seen;
                    return [];
                }
                var out = [];
                now.forEach(function (c, i) {
                    c.items.forEach(function (item, type) {
                        // Empty with nothing missing: the game had not filled it in yet.
                        if (before[i].items[type] === null && !before[i].missing)
                            before[i].items[type] = item;
                        if (item === null || item === before[i].items[type]) {
                            delete told[key(i, type)];
                            return;
                        }
                        if (told[key(i, type)] !== item)
                            out.push({ car: i + 1, type: type, item: item });
                    });
                });
                return out;
            },
            told: function (parts) {
                parts.forEach(function (p) { told[key(p.car - 1, p.type)] = p.item; });
            }
        };
    }

    function mount(std, store) {
        var data = std.game && std.game.data;
        if (!std.screen || std.screen.view !== "RaceWeekend" || !data || typeof data.get !== "function" || typeof std.game.require !== "function")
            return function () { };
        var gone = false;
        var native = Native.create(std);
        var watch = createWatch();
        var words = null;
        var screen = "";
        var timer = null;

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

        function on(part) {
            return data.get(["Parts", "Types", String(part.type)], "installedOnCar" + part.car + "Item", null) === part.item;
        }

        function tell(n, parts) {
            var who = driver(n);
            var title = Note.title((who ? who + ": " : "") + parts.map(function (p) { return partName(p.type); }).join(", "));
            return Tell.say([title, YELLOW, ICON, undefined, Note.description(std, Note.clip(title, text(KEY) || STAYS)), { duration: SHOW_MS }],
                function () { return !gone && !inSession() && parts.some(on); });
        }

        function inSession() {
            return !!(std.race && std.race.session && std.race.session.inSession);
        }

        function look() {
            timer = null;
            if (gone)
                return;
            if (inSession() || !guestOf(store.get()))
                watch.forget();
            else {
                var changed = watch.look({ stage: data.get(["Weekend"], "currentStage", null), setup: screen === SETUP }, fitted(data));
                CARS.forEach(function (n) {
                    var parts = changed.filter(function (p) { return p.car === n; });
                    if (parts.length && tell(n, parts)) {
                        watch.told(parts);
                        std.log.info("parts: the host's game does not get a part change of car " + n + ": " + parts.map(function (p) { return TYPES[p.type]; }).join(", "));
                    }
                });
            }
            timer = setTimeout(look, LOOK_MS);
        }

        native.watchScreen(function (at) { screen = at.name; });
        std.game.require(WORDS).then(function (m) {
            words = m && typeof m.translate === "function" ? m : null;
        }, function () { return null; });
        look();

        return function () {
            gone = true;
            clearTimeout(timer);
            native.remove();
        };
    }

    return { id: "parts", mount: mount, model: { guestOf: guestOf, fitted: fitted, createWatch: createWatch, KEY: KEY, STAYS: STAYS } };
});
