// A guest's pit screen lists the tyre sets of its own game, which stays as it was when the session loaded. The host's game
// has the real ones, and its room tells which set is on each car, what is left of every set and which are gone. This draws
// those in the game's own list, comparison and overview. It changes what the page shows and never the game.
define(["./native"], function (Native) {
    "use strict";

    var STRATEGY = "project/modules/raceWeekend/strategy/";
    var OPTIONS = "project/modules/raceWeekend/pitOptions/";
    var AVAILABLE = 0;
    var RETURNED = 2;
    var NEW = 100;
    // The host's word is in whole percent.
    var SAME = 0.015;
    // Laps left and lap time are worked out by the game, for the tyres it has itself.
    var UNKNOWN = "Not known";
    // More laps of fuel than this on top of the planned run get a hint.
    var SPARE_LAPS = 3;
    // EPitStopState: the stop is called.
    var REQUESTED = 1;
    var NO_PARTS = "The host's game can't replace parts on your car yet. If there are spare ones, it fits them when the session ends.";

    function list(v) {
        return Array.isArray(v) ? v : [];
    }

    function number(v) {
        return typeof v === "number" && isFinite(v);
    }

    // What the host's game has for a car: { on: set, left: { set: percent }, type: { set: type }, gone: { set: true } }, or
    // null when it says nothing.
    function carOf(live, car) {
        var race = live && live.race;
        var said = race && race.in_session !== false ? list(race.tyres).filter(function (t) { return t && t.car === Number(car); })[0] : null;
        if (!said || !number(said.set) || !number(said.left))
            return null;
        var out = { on: said.set, left: {}, type: {}, gone: {}, all: list(said.sets).length > 0 };
        list(said.sets).forEach(function (row) {
            out.type[row[0]] = row[1];
            out.left[row[0]] = row[2];
            if (row[3])
                out.gone[row[0]] = true;
        });
        // The set's own row keeps what it had when it came on.
        out.left[said.set] = said.left;
        return out;
    }

    // A set as the host's game has it. `tyre` is the page's own, and comes back itself where nothing is known.
    function setOf(told, tyre) {
        if (!told || !tyre || !number(told.left[tyre.index]) || (tyre.index in told.type && told.type[tyre.index] !== tyre.type))
            return tyre;
        var left = told.left[tyre.index] / 100;
        var state = told.gone[tyre.index] ? RETURNED : tyre.state === RETURNED ? AVAILABLE : tyre.state;
        var same = number(tyre.wear) && Math.abs(tyre.wear - left) < SAME;
        return Object.assign({}, tyre, { wear: left, state: state, estimated: tyre.estimated === true || !same });
    }

    // The set on the car, which can be another one than the page's own game has there.
    function currentOf(told, tyre) {
        if (tyre && tyre.index === told.on)
            return setOf(told, tyre);
        return !(told.on in told.type) ? tyre : { index: told.on, type: told.type[told.on], wear: told.left[told.on] / 100, state: AVAILABLE, estimated: true };
    }

    function mapped(node, fn) {
        if (Array.isArray(node))
            return node.map(function (n) { return mapped(n, fn); });
        if (!node || typeof node !== "object" || node.nodeName === undefined)
            return node;
        var next = fn(node);
        return next !== node || !node.children || !node.children.length ? next : Native.rebuild(node, node.attributes, mapped(Array.prototype.slice.call(node.children), fn));
    }

    // One button of the game's list, with what it hands on when it is chosen or looked at.
    function button(node, told, grid) {
        var a = node.attributes;
        var tyre = setOf(told, a);
        var next = {
            wear: tyre.wear, state: tyre.state, isCurrent: a.index === told.on,
            isReturned: tyre.state === RETURNED, disabled: tyre.state !== AVAILABLE
        };
        if (tyre !== a) {
            next.onSelect = function () { return grid.onSelect ? grid.onSelect(a.index, a.type, tyre.wear) : undefined; };
            next.onFocusChanged = function () {
                return grid.onFocus ? grid.onFocus({ index: a.index, type: a.type, wear: tyre.wear, state: tyre.state, stateReason: a.stateReason, lifeTimeLaps: a.lifeTimeLaps, lapTime: a.lapTime, estimated: tyre.estimated }) : undefined;
            };
        }
        return Native.rebuild(node, Object.assign({}, a, next), node.children);
    }

    // The overview's sets left per compound: only the ones the car still has and never drove count.
    function overview(told) {
        var free = [0, 0, 0, 0, 0];
        var all = [0, 0, 0, 0, 0];
        Object.keys(told.type).forEach(function (set) {
            var type = told.type[set];
            if (!(type in all))
                return;
            all[type] += 1;
            if (!told.gone[set] && told.left[set] === NEW)
                free[type] += 1;
        });
        return { compoundsAvailable: free, compoundsTotal: all };
    }

    // The laps and the lap time the game worked out for its own tyres, in the comparison's rows after the compound.
    function withoutEstimates(vnode, name, h) {
        return Native.inside(vnode, name, function (box) {
            var row = 0;
            var kids = Array.prototype.slice.call(box.children || []).map(function (k) {
                if (!Native.hasClass(k, "TyreComparisonGrid_row"))
                    return k;
                row += 1;
                if (row === 1 || !k.children || !k.children.length)
                    return k;
                var label = Array.prototype.slice.call(k.children).filter(function (n) { return Native.hasClass(n, "TyreComparisonGrid_rowLabel"); });
                var a = Object.assign({}, k.attributes, { className: String(k.attributes.className || "").replace(/\b(positive|negative)\b/g, "").trim() });
                return Native.rebuild(k, a, label.concat([h("div", { className: "TyreComparisonGrid_rowValue" }, UNKNOWN)]));
            });
            return Native.rebuild(box, box.attributes, kids);
        });
    }

    // The game's pit screen counts a set as a change when it is not the one it has for the car. That is the host's.
    // `ordered`: the set of a stop that is called already. It can be the one the guest's own game has on the car.
    function follow(helper, told, ordered) {
        if (helper._currentTyreID === told.on)
            return;
        var chosen = helper._selectedTyreID !== -1 && (helper._selectedTyreID !== helper._currentTyreID || helper._selectedTyreID === ordered);
        helper._currentTyreID = told.on;
        if (chosen) {
            // The game reckons no time for its own set, and takes a stop without any as called off.
            if (!helper._tyreConfigTime)
                helper._tyreConfigTime = helper._replaceTyresTime;
            return;
        }
        helper._selectedTyreID = told.on;
        if (told.on in told.type)
            helper._selectedTyreType = told.type[told.on];
    }

    function fuelText(laps) {
        return number(laps) && laps > SPARE_LAPS ? "This run takes fuel for " + laps + " laps more than it needs. The weight makes the car slower." : null;
    }

    function mount(std, store) {
        if (!std.screen || std.screen.view !== "RaceWeekend" || !std.game || !std.game.require)
            return function () { };
        var native = Native.create(std);
        var on = true;

        function guest() {
            var live = on && store.get().live;
            var me = list(live && live.members).filter(function (m) { return m.id === live.me; })[0];
            return me && !me.host && !me.spectator ? live : null;
        }

        function told(car) {
            var live = guest();
            return live ? carOf(live, car) : null;
        }

        // Laps the host's set has left, or null. The game works them out for its own tyres, which only holds for the host's
        // while the same is left of them.
        function lapsLeft(car, set) {
            var host = told(car);
            var get = function (prop) { return std.game.data ? std.game.data.get(["Weekend", "TyreSets", String(car), String(set)], prop, null) : null; };
            var own = get("wear");
            var laps = get("lifeTimeLaps");
            return host && number(host.left[set]) && number(own) && number(laps) && Math.abs(own - host.left[set] / 100) < SAME ? laps : null;
        }

        // The game stops Confirm for a set with too few laps left. A guest is only stopped where the host's laps are known.
        function limit(helper) {
            if (Object.prototype.hasOwnProperty.call(helper, "hasTyreIssue"))
                return;
            var own = Object.getOwnPropertyDescriptor(Object.getPrototypeOf(helper), "hasTyreIssue");
            if (!own || !own.get)
                return;
            Object.defineProperty(helper, "hasTyreIssue", { configurable: true, get: function () {
                if (!guest())
                    return own.get.call(helper);
                var laps = lapsLeft(helper.carID, helper.selectedTyreID);
                return laps !== null && laps < helper.requiredTyreLapLife;
            } });
        }

        function orderedSet(helper) {
            if (helper.pitStopState !== REQUESTED || !std.game.data)
                return null;
            return std.game.data.get(["RaceSim", "PlayerCar" + helper.playerCar, "CarInteraction"], "newTyreSetID", null);
        }

        function line(h, text) {
            return h("div", { className: "CarSetupFuel_descr" }, text);
        }

        function racing() {
            var s = std.race && std.race.session;
            return !!s && (s.kind === "race" || s.kind === "sprint");
        }

        var panels = [
            native.wrap(STRATEGY + "TyreGrid", "TyreGrid", {
                when: function (props) { return !!told(props.carID); },
                render: function (vnode, it) {
                    var car = told(it.props.carID);
                    return mapped(vnode, function (n) {
                        return n.attributes && number(n.attributes.index) && "isCurrent" in n.attributes ? button(n, car, it.props) : n;
                    });
                }
            }),
            native.wrap(OPTIONS + "PitOptionsTyres", "PitOptionsTyres", {
                inner: true,
                when: function (props) { return !!props.pitHelper && !!guest(); },
                props: function (props) {
                    var car = told(props.pitHelper.carID);
                    limit(props.pitHelper);
                    if (car && racing())
                        follow(props.pitHelper, car, orderedSet(props.pitHelper));
                    return props;
                },
                state: function (shown, self) {
                    var car = told(self.props.pitHelper.carID);
                    if (!car)
                        return shown;
                    var out = Object.assign({}, shown, { currentTyre: currentOf(car, shown.currentTyre), nextTyre: setOf(car, shown.nextTyre) });
                    // The comparison leaves its second half empty while both are the same object.
                    out.focusedTyre = shown.focusedTyre === shown.currentTyre || (shown.focusedTyre && shown.focusedTyre.index === car.on) ? out.currentTyre : setOf(car, shown.focusedTyre);
                    return out;
                }
            }),
            native.wrap(OPTIONS + "PitDetails", "PitDetails", {
                inner: true,
                when: function (props) { return !!props.pitHelper && !!guest(); },
                props: function (props) {
                    limit(props.pitHelper);
                    return props;
                }
            }),
            native.wrap("project/components/TyreComparisonGrid", "TyreComparisonGrid", {
                when: function (props) { return !!props.currentTyre && !!props.focusedTyre; },
                render: function (vnode, it) {
                    var current = it.props.currentTyre.estimated;
                    var focused = it.props.focusedTyre.estimated;
                    var out = current ? withoutEstimates(vnode, "TyreComparisonGrid_current", it.h) : vnode;
                    return current || focused ? withoutEstimates(out, "TyreComparisonGrid_focused", it.h) : out;
                }
            }),
            native.wrap(STRATEGY + "TyreCompoundsInfoPanel", "TyreCompoundInfoPanel", {
                when: function (props) { return !!told(props.carID); },
                state: function (shown, self) {
                    var car = told(self.props.carID);
                    var out = Object.assign({}, shown, { currentTyreCondition: car.left[car.on] / 100 }, car.all ? overview(car) : {});
                    if (car.on in car.type)
                        out.currentTyreCompound = car.type[car.on];
                    return out;
                }
            }),
            // In a race the wing comes with the stop, which the host's game does.
            native.wrap(OPTIONS + "PitOptionsComponents", "PitOptionsComponents", {
                inner: true,
                when: function (props) { return !!props.isExpanded && !racing() && !!guest(); },
                render: function (vnode, it) { return Native.append(vnode, line(it.h, NO_PARTS)); }
            }),
            native.wrap(STRATEGY + "CarSetupFuel", "CarSetupFuelQualifying", {
                when: function () { return !!guest(); },
                render: function (vnode, it) {
                    var text = fuelText(it.state.additionalLapsOfFuel);
                    return text ? Native.append(vnode, line(it.h, text)) : vnode;
                }
            })
        ];
        var off = store.watch(function (s) { return s && s.live && s.live.race ? s.live.race.tyres : null; }, function () {
            panels.forEach(function (p) { p.redraw(); });
        });
        return function () {
            on = false;
            off();
            native.remove();
        };
    }

    return { id: "pitscreen", mount: mount, model: { carOf: carOf, setOf: setOf, overview: overview, follow: follow, fuelText: fuelText, REQUESTED: REQUESTED } };
});
