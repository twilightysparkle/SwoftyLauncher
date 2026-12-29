// What becomes of a guest's order, in the game's own driver panels. The order travels to the host's game; what the guest's
// panel shows of it comes back through the car's own values, which the game puts back when the host's car did not take
// them (native/f1m/core/orders.hpp, Echo). This file only says what those values and the room's answers prove.
define(["./kit", "./motion", "./native"], function (Kit, Motion, Native) {
    "use strict";

    var RW = "project/modules/raceWeekend/";
    var TICK_MS = 250;
    var STILL_MS = 3000;
    // Host seconds a value has to stay before it is the host's: the core gives up on it after 4 (Echo::PATIENCE).
    var HOLD_S = 5;
    var JUMP_S = 30;
    var RETURN_MS = 1500;
    var UNSEEN_S = 2;
    var OUT_S = 15;
    var QUIET_MS = 8000;
    var BLIND_MS = 10000;
    var FRESH_MS = 500;
    var SHOWN_MS = { taken: 3000, unconfirmed: 5000, refused: 9000, returned: 9000, noanswer: 9000, lost: 9000 };
    var NOT_CALLED = 0;
    var IN_GARAGE = 6;

    // kind: value = the car's own value comes back from the host; called / uncalled / out = the pit state does; none =
    // only a refusal does. quiet orders are choices on a screen that ends with one confirm: shown only when refused.
    var ORDERS = {
        pace: { group: "pace", kind: "value", prop: "tyreWearStrategy", title: "Pace" },
        lift_coast: { group: "fuel", kind: "value", prop: "liftAndCoastStrategy", title: "Fuel" },
        ers: { group: "ers", kind: "value", prop: "ersStrategy", title: "ERS" },
        ers_overtake: { group: "battle", kind: "value", prop: "ersOvertakeAssist", title: "Battle assist" },
        clear_air: { group: "air", kind: "value", prop: "avoidDirtyAir", title: "Clear air" },
        kerbs: { group: "kerbs", kind: "value", prop: "avoidKerbs", title: "Avoid kerbs" },
        defend: { group: "defend", kind: "value", prop: "defenceStrategy", title: "Defending" },
        attack: { group: "attack", kind: "value", prop: "overtakeStrategy", title: "Overtaking" },
        team_orders: { group: "team", kind: "value", prop: "allowTeamMatePast", title: "Let past" },
        pit_request: { group: "pit", kind: "called", prop: "pitStopState", title: "Pit stop", say: "Box" },
        pit_call_in: { group: "pit", kind: "called", prop: "pitStopState", title: "Pit", say: "Come in" },
        pit_cancel: { group: "pit", kind: "uncalled", prop: "pitStopState", title: "Pit", say: "Stay out" },
        pit_release: { group: "out", kind: "out", prop: "pitStopState", title: "Send out", say: "" },
        delay_pit: { group: "later", kind: "none", title: "Pit stop", say: "One lap later", onlyOn: true },
        delay_pit_if_infront: { group: "later", kind: "none", title: "Pit stop", say: "Wait if the car ahead stops", onlyOn: true },
        pit_on_sc: { group: "safety", kind: "none", title: "Pit stop", say: "On a safety car", onlyOn: true },
        retire: { group: "retire", kind: "none", title: "Retire", say: "" },
        auto_stop: { group: "plan", kind: "none", title: "Run plan", say: "Stop" },
        setup_submit: { group: "setup", kind: "none", title: "Set-up", say: "" },
        car_driver: { group: "driver", kind: "none", title: "Driver", say: "", quiet: true },
        car_setup: { group: "setup", kind: "none", title: "Set-up", say: "", quiet: true },
        setup_update: { group: "setup", kind: "none", title: "Set-up", say: "", quiet: true },
        setup_preview: { group: "setup", kind: "none", title: "Set-up", say: "", quiet: true },
        setup_cancel: { group: "setup", kind: "none", title: "Set-up", say: "", quiet: true },
        setup_best: { group: "setup", kind: "none", title: "Set-up", say: "", quiet: true },
        run_plan: { group: "setup", kind: "none", title: "Set-up", say: "", quiet: true },
        tyre_select: { group: "setup", kind: "none", title: "Tyres", say: "", quiet: true },
        fuel_load: { group: "setup", kind: "none", title: "Fuel load", say: "", quiet: true },
        quali_replace_part: { group: "parts", kind: "none", title: "New parts", say: "", quiet: true }
    };

    // What a car takes before its session. Everything else is an answer from a session, also when it was never settled.
    var EARLY = ["pace", "fuel", "ers", "driver", "setup", "parts"];

    // The game's own names for its modes, by value.
    var LABELS = {
        pace: ["[PACE_ATTACK]", "[PACE_AGGRESSIVE]", "[PACE_STANDARD]", "[PACE_LIGHT]", "[PACE_CONSERVE]"],
        fuel: ["[LIFT_COAST_PUSH]", "[LIFT_COAST_BALANCED]", "[LIFT_COAST_CONSERVE]"]
    };

    // What the core and the room answer, in the player's words. First match wins.
    var REASONS = [
        [/retiring/, "Car is retiring"],
        [/already in the pits/, "Already in the pits"],
        [/no pit call to cancel/, "No stop to cancel"],
        [/pit release block|release hold/, "Can't leave garage"],
        [/race this weekend live/, "Not raced together"],
        [/session is over/, "Session is over"],
        [/given in another session/, "For another session"],
        [/has not started/, "Session not started"],
        [/had already started/, "Session has started"],
        [/went on to another session/, "Host has moved on"],
        [/^car \d+ is not .+'s$/, "Not your car"],
        [/does not say whose/, "Host isn't ready yet"],
        [/no race session/, "Host has no session"],
        [/is not in this session|not a car index/, "Car not in session"],
        [/already on the car/, "Already on this set"],
        [/does not have that tyre set/, "Car lacks that set"],
        [/another compound/, "Another compound"],
        [/do not change during a race/, "Fixed during a race"],
        [/replace parts on your car/, "Host can't fit parts"],
        // A car the set-up screen can still fuel says so; the rest only say what is wrong.
        [/Set the car up first/, "Add fuel in set-up"],
        [/enough fuel left/, "Not enough fuel"],
        [/launcher 1\.13\.25 or newer/, "Both need 1.13.25"],
        [/session is switched off/, "Set-up is locked now"],
        [/set[- ]up (another player's car )?during a session/, "Set-up is locked now"],
        [/not in its garage/, "Must be in its garage"],
        [/still being fitted/, "Set-up being fitted"],
        [/not captured yet|not there yet|unavailable/, "Host isn't ready yet"],
        [/did not take/, "Host's game refused"]
    ];
    var REFUSED = "Host's game said no";
    // What the host's core says went wrong after the car had its set-up.
    var NOTES = [
        [/pit lane start/, "Pit start not checked"],
        [/breaks parc ferme/, "Locked parts not taken"],
        [/run plan/, "Run plan not taken"]
    ];
    // The core keeps the confirm of a set-up in a guest's game unless the room says that the host's game can take one.
    var NO_SET_UP = "Both players need launcher 1.13.25 or newer to change the set-up during a session.";
    var SET_UP_OFF = "Changing the set-up during a session is switched off right now. Set the car up before the session starts.";
    var NOTICE = /^The host's game refused your (\S*) order: ([\s\S]*)$/;

    function has(o, k) {
        return Object.prototype.hasOwnProperty.call(o, k);
    }

    function specOf(command) {
        return has(ORDERS, String(command)) ? ORDERS[command] : null;
    }

    function plainReason(reason) {
        var text = String(reason || "");
        for (var i = 0; i < REASONS.length; i++)
            if (REASONS[i][0].test(text))
                return REASONS[i][1];
        return REFUSED;
    }

    function plainNote(note) {
        var hit = note ? NOTES.filter(function (n) { return n[0].test(String(note)); }) : [];
        return hit.map(function (n) { return n[1]; }).join(", ") || null;
    }

    function refusalOf(notice) {
        var m = notice && notice.kind === "order_refused" ? NOTICE.exec(String(notice.text || "")) : null;
        if (!m)
            return null;
        var car = /\bcar (\d+)\b/.exec(m[2]);
        return { command: m[1], car: car ? Number(car[1]) : null, reason: m[2] };
    }

    function same(a, b) {
        return a !== undefined && a !== null && Number(a) === Number(b);
    }

    function matches(order, now) {
        if (order.kind === "value")
            return same(now, order.want);
        if (now === undefined || now === null)
            return false;
        if (order.kind === "uncalled")
            return now === NOT_CALLED;
        if (order.kind === "called")
            return now !== NOT_CALLED && now !== IN_GARAGE;
        return order.kind === "out" && now !== IN_GARAGE;
    }

    function open(order) {
        return order.state === "sent" || order.state === "waiting";
    }

    function failed(order) {
        return order.state === "refused" || order.state === "returned" || order.state === "noanswer" || order.state === "lost";
    }

    // opts: read(car, prop) the car's value on this screen, clock() the host's session second or null, paused() whether the
    // room says the host's game is paused (true, false, or null when it doesn't say), changed(orders that changed), fixed()
    // whether a set-up can't change in this session, whyFixed() why not.
    function createTracker(opts) {
        var orders = [];
        var values = {};
        var clock = null;
        var movedAt = null;
        var gone = false;
        var changed = opts.changed || function () { };

        function put(order, state, now, why) {
            if (order.state === state && order.why === (why || null))
                return false;
            order.state = state;
            order.why = why || null;
            if (!open(order))
                order.settledAt = now;
            return true;
        }

        function tell(list) {
            if (list.length)
                changed(list);
        }

        function current(car, group) {
            return orders.filter(function (o) { return o.car === car && o.group === group; })[0] || null;
        }

        function still(now) {
            if (opts.paused && opts.paused() === true)
                return true;
            return clock !== null && movedAt !== null && now - movedAt >= STILL_MS;
        }

        // The host's seconds that went by since the last look. A jump is a new session or a catch-up, not time held.
        function advance(now) {
            var next = opts.clock();
            var by = 0;
            if (typeof next !== "number" || !isFinite(next)) {
                clock = null;
                return 0;
            }
            if (clock === null)
                movedAt = now;
            else if (next !== clock) {
                by = Math.abs(next - clock);
                by = by > JUMP_S ? 1 : by;
                movedAt = now;
            }
            clock = next;
            return by;
        }

        function look(order, now, by) {
            var waits = still(now);
            order.held += by;
            if (order.kind === "none") {
                if (waits)
                    return put(order, "waiting", now);
                put(order, "sent", now);
                return now - order.at >= QUIET_MS && put(order, "unconfirmed", now);
            }
            if (order.accepted)
                return put(order, waits ? "waiting" : "taken", now);
            var is = opts.read(order.car, order.prop);
            if (is === undefined || is === null)
                return now - order.at >= QUIET_MS && !waits ? put(order, "unconfirmed", now) : put(order, waits ? "waiting" : "sent", now);
            var match = matches(order, is);
            if (match && (order.leftAt !== null || order.kind === "out"))
                return put(order, "taken", now);
            if (match) {
                order.seen = true;
                if (order.held >= HOLD_S)
                    return put(order, "taken", now);
            } else if (order.kind === "out") {
                if (order.held >= OUT_S)
                    return put(order, "noanswer", now);
            } else if (order.seen || order.held >= UNSEEN_S) {
                order.leftAt = order.leftAt === null ? now : order.leftAt;
                if (now - order.leftAt >= RETURN_MS)
                    return put(order, "returned", now);
            }
            if (clock === null && now - order.at >= BLIND_MS && !waits)
                return put(order, "unconfirmed", now);
            if (order.leftAt !== null)
                return false;
            return put(order, waits ? "waiting" : "sent", now);
        }

        function valueOf(spec, args) {
            var a = args || {};
            if (spec.kind === "value")
                return Array.isArray(a.values) ? a.values[0] : a.value;
            return null;
        }

        function refuse(order, reason, now, unsure) {
            order.unsure = !!unsure;
            return put(order, "refused", now, plainReason(reason));
        }

        return {
            // A value changed on this screen: remembered, so a refused order can show the one before it.
            value: function (car, group, is, now) {
                var key = car + ":" + group;
                var was = values[key];
                if (!was || !same(was.is, is))
                    values[key] = { is: is, before: was ? was.is : undefined, at: now };
            },
            // `early`: given before the session, so what this session allows does not decide it.
            press: function (data, now, early) {
                var spec = data && specOf(data.command);
                if (!spec || typeof data.car !== "number")
                    return null;
                if (spec.onlyOn && !(data.args && data.args.value))
                    return null;
                var old = current(data.car, spec.group);
                if (old && spec.quiet && !old.quiet && open(old))
                    return null;
                var want = valueOf(spec, data.args);
                var known = values[data.car + ":" + spec.group];
                var order = {
                    car: data.car, command: data.command, group: spec.group, kind: spec.kind, prop: spec.prop || null,
                    title: spec.title, say: spec.say, quiet: !!spec.quiet, want: want, at: now, pressedAt: data.at || now,
                    before: known ? (same(known.is, want) && now - known.at <= FRESH_MS ? known.before : known.is) : undefined,
                    state: "sent", why: null, note: null, unsure: false, accepted: false, held: 0, seen: false, leftAt: null, settledAt: null
                };
                orders = orders.filter(function (o) { return o !== old; }).concat([order]);
                if (clock === null)
                    advance(now);
                if (!early && order.group === "setup" && !order.quiet && opts.fixed && opts.fixed())
                    refuse(order, opts.whyFixed ? opts.whyFixed() : NO_SET_UP, now);
                else if (gone)
                    put(order, "lost", now);
                else if (still(now))
                    put(order, "waiting", now);
                tell([order]);
                return order;
            },
            // An order from before the session: the car's value here says nothing of it, only the room's answer does.
            adopt: function (a, now) {
                var o = this.press({ car: a.car, command: a.command, args: { value: true }, at: a.pressed_at }, now, true);
                if (!o)
                    return;
                o.kind = "none";
                o.want = null;
                o.pressedAt = a.pressed_at;
                if (a.state === "refused" && refuse(o, a.reason, now))
                    tell([o]);
            },
            // Today's only answer: a notice with the order's name and the reason, but not the car.
            notice: function (notice, now) {
                var r = refusalOf(notice);
                var spec = r && specOf(r.command);
                if (!spec)
                    return [];
                var hit = orders.filter(function (o) {
                    return o.group === spec.group && (open(o) || o.state === "unconfirmed") && (r.car === null || o.car === r.car);
                });
                hit.forEach(function (o) { refuse(o, r.reason, now, hit.length > 1); });
                tell(hit);
                return hit;
            },
            // The room's own list of orders, once it has one: [{ car, command, pressed_at, state, reason }].
            answers: function (list, now) {
                var hit = [];
                (Array.isArray(list) ? list : []).forEach(function (a) {
                    var spec = a && specOf(a.command);
                    var o = spec && current(a.car, spec.group);
                    var unsure = !!o && o.state === "refused" && o.unsure;
                    if (!o || !(open(o) || o.state === "unconfirmed" || unsure) || o.pressedAt !== a.pressed_at)
                        return;
                    if (a.state === "refused" ? refuse(o, a.reason, now) || unsure : a.state === "ok" && !o.accepted) {
                        if (a.state === "ok") {
                            o.accepted = true;
                            o.unsure = false;
                            o.note = plainNote(a.note);
                            put(o, still(now) ? "waiting" : "taken", now);
                        }
                        hit.push(o);
                    }
                });
                tell(hit);
                return hit;
            },
            hostGone: function (is, now) {
                gone = !!is;
                var hit = gone ? orders.filter(open) : [];
                hit.forEach(function (o) { put(o, "lost", now); });
                tell(hit);
            },
            tick: function (now) {
                var by = advance(now);
                var hit = orders.filter(function (o) { return open(o) && look(o, now, by); });
                orders = orders.filter(function (o) {
                    var over = !open(o) && now - o.settledAt >= SHOWN_MS[o.note ? "refused" : o.state];
                    if (over)
                        hit.push(o);
                    return !over;
                });
                tell(hit);
                return orders.length > 0;
            },
            busy: function () { return orders.length > 0; },
            // What a car's line shows: what went wrong first, then what is under way, then what is done; the newest of each.
            view: function (car) {
                var best = null;
                orders.forEach(function (o) {
                    if (o.car !== car || (o.quiet && !failed(o)))
                        return;
                    o.rank = failed(o) ? 3 : open(o) ? 2 : 1;
                    if (!best || o.rank > best.rank || (o.rank === best.rank && o.at >= best.at))
                        best = o;
                });
                return best;
            },
            order: current,
            clear: function () {
                orders = [];
                values = {};
                clock = null;
                movedAt = null;
            }
        };
    }

    // The value a mode list marks as chosen: the car's own, but the old one as soon as an order for it is known to have
    // failed, although the game puts its value back only some seconds later.
    function chosen(order, is) {
        return order && failed(order) && order.before !== undefined && same(is, order.want) ? order.before : is;
    }

    // What the driver panel's name row says: `title: word` in its free room, and after a failure the reason behind
    // the driver's short name, where the full name stands.
    function lineOf(order, info) {
        if (!order)
            return null;
        var host = (info && info.host) || "The host";
        var label = (info && info.label) || function () { return ""; };
        var out = { title: order.title, word: "sent", reason: "", tone: "waiting" };
        switch (order.state) {
            case "waiting":
                out.word = info && info.paused === true ? "host paused" : "waiting";
                break;
            case "taken":
                out.word = order.kind === "called" ? "called" : "done";
                out.tone = "ready";
                out.reason = order.note || "";
                break;
            case "refused":
                out.word = order.unsure ? "maybe refused" : "refused";
                out.tone = "lost";
                out.reason = order.why;
                break;
            case "returned":
                var back = order.kind === "value" && order.before !== undefined ? label(order.group, order.before) : "";
                out.word = "refused";
                out.tone = "lost";
                out.reason = back ? "Stays on " + back : "Car didn't take it";
                break;
            case "noanswer":
                out.word = "no answer";
                out.tone = "warning";
                out.reason = "Still in the garage";
                break;
            case "lost":
                out.word = "not sent";
                out.tone = "lost";
                out.reason = host + " is away";
                break;
            case "unconfirmed":
                out.tone = "plain";
                break;
        }
        return out;
    }

    // Whether parc ferme holds a car's set-up: from its first lap out in the first part of qualifying on. A game that shows
    // the host's session is not sure to lock its own screen then, and the host's game starts the car from the pit lane.
    function locked(session, ran) {
        if (session.kind !== "qualifying" && session.kind !== "sprint-qualifying")
            return false;
        return !/1$/.test(String(session.stageName)) || !!ran;
    }

    // The set-up rows of the pit options as the game draws them for a locked car: its own dialog then asks first.
    function lockRows(vnode) {
        if (!vnode || typeof vnode !== "object" || vnode.nodeName === undefined)
            return vnode;
        var a = vnode.attributes || {};
        if (typeof a.onBreakParcFerme === "function")
            return Object.assign({}, vnode, { attributes: Object.assign({}, a, { canEditFullCarSetup: false }) });
        var touched = false;
        var list = (vnode.children || []).map(function (c) {
            var next = lockRows(c);
            touched = touched || next !== c;
            return next;
        });
        return touched ? Object.assign({}, vnode, { children: list }) : vnode;
    }

    function guestOf(live) {
        var me = live ? (live.members || []).filter(function (m) { return m.id === live.me; })[0] : null;
        return !!(live && live.race && !live.not_live && me && !me.host && !me.spectator);
    }

    function guestIn(live) {
        return guestOf(live) && !!live.race.session;
    }

    // Between two sessions, where a guest sets its cars up for the next one.
    function guestBefore(live) {
        return guestOf(live) && !live.race.session;
    }

    // Whether an order is for the stage this game is at, as far as the room says for which one it was given.
    function forStage(order, stage) {
        return typeof order.stage !== "number" || typeof stage !== "number" || order.stage === stage;
    }

    // What the room says of a car's orders for the coming session, those after `from`: what went wrong first, then what
    // the host still has to give its game, then what the game has; the newest of each.
    function beforeStart(list, from, car, away, stage) {
        var groups = {};
        (Array.isArray(list) ? list : []).forEach(function (a) {
            var spec = a && a.car === car && a.id > from && a.state !== "replaced" && forStage(a, stage) ? specOf(a.command) : null;
            if (spec && EARLY.indexOf(spec.group) >= 0)
                groups[spec.group] = { id: a.id, title: spec.title, kind: "none", why: a.state === "refused" ? plainReason(a.reason) : null,
                    state: a.state === "refused" ? "refused" : a.state === "ok" ? "taken" : away ? "lost" : "sent" };
        });
        var rank = function (o) { return failed(o) ? 3 : open(o) ? 2 : 1; };
        return Object.keys(groups).map(function (g) { return groups[g]; }).sort(function (a, b) {
            return rank(b) - rank(a) || b.id - a.id;
        })[0] || null;
    }

    function withClass(vnode, name) {
        return Object.assign({}, vnode, { attributes: Object.assign({}, vnode.attributes, { className: vnode.attributes.className + " " + name }) });
    }

    function newest(list, but) {
        return (Array.isArray(list) ? list : []).reduce(function (id, a) { return a && a.state !== but && a.id > id ? a.id : id; }, 0);
    }

    // The last order of the sessions before, from one list of the room to the next; null while the room has said nothing.
    // A room that says nothing for a moment forgets nothing, and one joined again counts its orders from one.
    function lastBefore(from, list) {
        if (!Array.isArray(list))
            return from;
        // Those still on their way are for the session to come; of the others a page that just opened can't tell.
        if (from === null)
            return newest(list, "sent");
        return newest(list) < from ? 0 : from;
    }

    function mapRows(vnode, attr, fn) {
        if (!vnode || typeof vnode !== "object" || vnode.nodeName === undefined)
            return vnode;
        var a = vnode.attributes || {};
        if (a[attr] !== undefined && typeof a.onSelect === "function")
            return Object.assign({}, vnode, { attributes: Object.assign({}, a, fn(a[attr], a)) });
        var touched = false;
        var list = (vnode.children || []).map(function (c) {
            var next = mapRows(c, attr, fn);
            touched = touched || next !== c;
            return next;
        });
        return touched ? Object.assign({}, vnode, { children: list }) : vnode;
    }

    // The class that really draws behind the game's decorators. A DataStoreComponent keeps its render on each instance
    // and calls the class above it, so that one is the one to wrap.
    function drawing(Class) {
        for (var deep = 0; deep < 6 && typeof Class === "function"; deep++) {
            var name = String(Class.name);
            if (/ \(DataStoreComponent\)$/.test(name))
                Class = Object.getPrototypeOf(Class);
            else if (/ \((Focusable|TutorialComponent)\)$/.test(name)) {
                var v = Class.prototype.render.call({ state: {}, props: {} }, {}, {});
                if (!v || typeof v.nodeName !== "function")
                    return null;
                Class = v.nodeName;
            } else
                return Class;
        }
        return null;
    }

    function carIn(context) {
        var m = Array.isArray(context) ? /^PlayerCar([12])$/.exec(String(context[context.length - 1])) : null;
        return m ? Number(m[1]) : null;
    }

    function mount(std, store) {
        if (!std.screen || std.screen.view !== "RaceWeekend")
            return function () { };
        var h = std.h;
        var data = std.game.data;
        var removed = false;
        var on = null;
        var early = null;
        var from = null;
        var code = null;
        var last = 0;
        var stage = null;
        var labels = null;
        var release = Kit.use(std);
        std.game.require("common/core/Localisation").then(function (m) { labels = m; }, function () { return null; });

        function live() {
            var s = store.get();
            return (s && s.room && s.live) || null;
        }

        function hostName() {
            var l = live();
            var host = l ? (l.members || []).filter(function (m) { return m.host; })[0] : null;
            var name = host && host.name ? String(host.name) : "The host";
            return name.length > 16 ? name.slice(0, 15) + "…" : name;
        }

        function pausedByRoom() {
            var l = live();
            var is = l && l.race ? l.race.paused : undefined;
            return is === undefined ? null : !!is;
        }

        function text(key) {
            return typeof key === "string" && labels && typeof labels.translate === "function" ? labels.translate(key) : "";
        }

        function labelOf(group, value) {
            if (group === "ers") {
                var util = std.game.peek("project/data/RaceWeekendUtil");
                var mark = util && util.getERSStrategyMarkup ? util.getERSStrategyMarkup(value) : null;
                return mark && mark.label ? text(mark.label) : "";
            }
            if (has(LABELS, group))
                return LABELS[group][Number(value)] ? text(LABELS[group][Number(value)]) : "";
            return typeof value === "boolean" ? (value ? "On" : "Off") : "";
        }

        function indexOf(slot) {
            return data.get(["RaceSim", "PlayerCar" + slot], "index", null);
        }

        function slotOf(car) {
            return indexOf(1) === car ? 1 : indexOf(2) === car ? 2 : null;
        }

        function read(car, prop) {
            var slot = slotOf(car);
            return slot ? data.get(["RaceSim", "PlayerCar" + slot, "CarInteraction"], prop, undefined) : undefined;
        }

        function clock() {
            var s = std.race.session;
            return s.kind === "race" || s.kind === "sprint" ? s.raceTime : s.timeRemaining;
        }

        class OrderStatus extends std.preact.Component {
            componentDidMount() {
                if (on)
                    on.lines.push(this);
            }

            componentWillUnmount() {
                var self = this;
                if (on)
                    on.lines = on.lines.filter(function (x) { return x !== self; });
                if (self.base)
                    Motion.stop(self.base);
            }

            shouldComponentUpdate() {
                return true;
            }

            componentDidUpdate() {
                var o = this.order;
                var key = o ? o.at + o.group + o.state : "";
                if (key === this.moved || !this.base)
                    return;
                this.moved = key;
                if (!o)
                    return;
                if (o.state === "sent" || o.state === "waiting")
                    Motion.enter(this.base, "order-sent");
                else if (o.state === "taken")
                    Motion.enter(this.base, "order-confirmed", { sound: false });
                else if (failed(o))
                    Motion.enter(this.base, "order-refused");
            }

            render(props) {
                var line = on ? lineFor(props.slot) : null;
                this.order = on ? on.tracker.view(indexOf(props.slot)) : null;
                return h("div", { className: "f1m-orders-status" + (line ? " " + line.tone : "") + (props.focused ? " focused" : "") },
                    h("div", { className: "f1m-orders-title" }, line ? line.title + ":" : ""),
                    h("div", { className: "f1m-orders-word" }, line ? line.word : ""));
            }
        }

        function shortName(driver) {
            var at = ["DriverData", String(driver)];
            return text(data.get(at, "driverCode", "")) || text(data.get(at, "driverLastName", "")) || "This car";
        }

        function lineFor(slot) {
            return lineOf(on.tracker.view(indexOf(slot)), { host: hostName(), paused: pausedByRoom(), label: labelOf });
        }

        // The game's Native helper asks std for modules; it gets the drawing classes instead of the decorated ones.
        function plainStd() {
            return Object.create(std, { game: { value: { require: function (id) {
                return std.game.require(id).then(function (m) {
                    var out = {};
                    ["DriverPanelTopBar", "DriverCommandPit", "PitOptionsCarSetup", "PaceOverview", "FuelOverview", "ErsOverview"].forEach(function (name) {
                        if (m && m[name])
                            out[name] = drawing(m[name]);
                    });
                    return out;
                });
            } } } });
        }

        function rows(attr, group, prop) {
            return function (vnode, it) {
                var slot = carIn(it.props.playerCarContext);
                var car = slot ? indexOf(slot) : null;
                var order = car === null ? null : on.tracker.order(car, group);
                var is = car === null ? undefined : read(car, prop);
                var pick = chosen(order, is);
                return pick === is ? vnode : mapRows(vnode, attr, function (value) {
                    return { selected: same(value, pick) };
                });
            };
        }

        // Seen leaving its garage in this session, or with a lap from before this page looked.
        function ran(me, car) {
            return me.ran[std.race.session.stageName + ":" + car] === true ||
                data.get(["RaceSim", "RaceStandings", String(car)], "bestLapTime", 0) > 0;
        }

        function start() {
            var native = Native.create(plainStd());
            var me = { lines: [], pits: {}, home: {}, ran: {}, timer: null, watches: [], native: native, lists: [] };
            on = me;

            function run() {
                if (on === me && !me.timer)
                    me.timer = std.every(TICK_MS, function () {
                        if (!me.tracker.tick(Date.now()) && me.timer) {
                            me.timer.remove();
                            me.timer = null;
                        }
                    });
            }

            me.tracker = createTracker({
                read: read, clock: clock, paused: pausedByRoom, fixed: fixed, whyFixed: whyFixed,
                changed: function (list) {
                    if (on !== me)
                        return;
                    me.lines.slice().forEach(function (l) { l.enqueueForceUpdate(); });
                    me.bar.redraw();
                    if (list.some(function (o) { return o.group === "pace" || o.group === "fuel" || o.group === "ers"; }))
                        me.lists.forEach(function (w) { w.redraw(); });
                    // The game takes the button away on the press; a car that stays in the garage gets it back.
                    list.forEach(function (o) {
                        var pit = o.kind === "out" && failed(o) ? me.pits[slotOf(o.car)] : null;
                        if (pit && pit.base)
                            pit.setState({ pitStopState: read(o.car, "pitStopState") });
                    });
                    run();
                }
            });

            me.bar = native.wrap(RW + "driverPanel/DriverPanelTopBar", "DriverPanelTopBar", {
                when: function () { return on === me; },
                render: function (vnode, it) {
                    var slot = Number(it.props.playerCar);
                    var line = lineFor(slot);
                    // The reason can name the host: kit loads the letters the row's own font lacks.
                    if (line && line.reason)
                        Kit.model.gameText(line.reason);
                    var next = line && line.reason ? Native.inside(vnode, "DriverPanelTopBar_label", function (name) {
                        return Object.assign({}, name, {
                            attributes: Object.assign({}, name.attributes, { className: name.attributes.className + " f1m-orders-reason" }), children: [shortName(it.props.driverIndex) + ": " + line.reason]
                        });
                    }) : vnode;
                    return Native.inside(next, "DriverPanelTopBar_spacer", function (room) {
                        var focused = / focused\b/.test(room.attributes.className);
                        return Object.assign({}, room, {
                            attributes: Object.assign({}, room.attributes, { className: room.attributes.className + " f1m-orders-room" }),
                            children: [h(OrderStatus, { key: "f1m-orders", slot: slot, focused: focused })]
                        });
                    });
                }
            });
            native.wrap(RW + "driverPanel/pitting/DriverCommandPit", "DriverCommandPit", {
                when: function (props, self) {
                    var slot = carIn(props.context);
                    if (slot)
                        me.pits[slot] = self;
                    return on === me && !!slot;
                },
                // Says why at once, in place of a screen whose confirm would go nowhere.
                render: function (vnode, it) {
                    return !fixed() ? vnode : mapRows(vnode, "outcome", function (outcome) {
                        return outcome !== "Reconfigure" ? {} : { onSelect: function () {
                            var car = indexOf(carIn(it.props.context));
                            if (on !== me || car === null)
                                return;
                            if (Kit.toast)
                                Kit.toast("Set-up", { text: whyFixed(), tone: "waiting" });
                            me.tracker.press({ car: car, command: "setup_submit", args: {}, at: Date.now() }, Date.now());
                        } };
                    });
                }
            });
            native.wrap(RW + "pitOptions/PitOptionsCarSetup", "PitOptionsCarSetup", {
                when: function (props) {
                    var car = props.pitHelper ? indexOf(props.pitHelper.playerCar) : null;
                    return on === me && car !== null && locked(std.race.session, ran(me, car));
                },
                render: lockRows
            });
            [1, 2].forEach(function (slot) {
                me.watches.push(data.watch(["RaceSim", "PlayerCar" + slot, "CarInteraction"], "pitStopState", function (v) {
                    var car = indexOf(slot);
                    var key = std.race.session.stageName + ":" + car;
                    if (on !== me || car === null || typeof v !== "number")
                        return;
                    if (v === IN_GARAGE)
                        me.home[key] = true;
                    else if (me.home[key])
                        me.ran[key] = true;
                }));
            });
            [[RW + "driverPanel/pace/PaceOverview", "PaceOverview", "tyreWearStrategy", "pace", "tyreWearStrategy"],
                [RW + "driverPanel/fuel/FuelOverview", "FuelOverview", "liftAndCoastStrategy", "fuel", "liftAndCoastStrategy"],
                [RW + "driverPanel/ers/ErsOverview", "ErsOverview", "ersStrategy", "ers", "ersStrategy"]].forEach(function (p) {
                me.lists.push(native.wrap(p[0], p[1], { when: function () { return on === me; }, render: rows(p[2], p[3], p[4]) }));
                [1, 2].forEach(function (slot) {
                    me.watches.push(data.watch(["RaceSim", "PlayerCar" + slot, "CarInteraction"], p[4], function (v) {
                        var car = indexOf(slot);
                        if (on === me && car !== null)
                            me.tracker.value(car, p[3], v, Date.now());
                    }));
                });
            });
            me.watches.push(std.native.on("race.local_command", function (d) {
                if (on === me && d && slotOf(d.car))
                    me.tracker.press(d, Date.now());
            }));
            me.tracker.hostGone(!!(live() || {}).host_left, Date.now());
            (ordersIn(store.get()) || []).forEach(function (a) {
                if (a.id > from && forStage(a, stage) && (a.state === "sent" || (a.state === "refused" && Date.now() - a.at < SHOWN_MS.refused)))
                    me.tracker.adopt(a, Date.now());
            });
        }

        function stop() {
            var me = on;
            on = null;
            if (!me)
                return;
            if (me.timer)
                me.timer.remove();
            me.watches.forEach(function (w) { if (w && w.remove) w.remove(); });
            me.lines.forEach(function (l) { if (l.base) Motion.stop(l.base); });
            me.tracker.clear();
            me.native.remove();
        }

        function fixed() {
            var l = live();
            return !(l && l.race && l.race.session_setup === true);
        }

        function whyFixed() {
            var l = live();
            return l && l.race && l.race.session_setup_off === true ? SET_UP_OFF : NO_SET_UP;
        }

        function follow(guest) {
            if (guest && !on)
                start();
            else if (!guest)
                stop();
        }

        function ordersIn(s) {
            return (s && s.live && s.live.race && s.live.race.orders) || null;
        }

        // The slot whose driver a row of the set-up screens shows: the same row stands for other drivers too.
        function slotOfRow(props) {
            var slot = Number(props.carNumber);
            var driver = slot === 1 || slot === 2 ? data.get(["RaceSim", "PlayerCar" + slot], "driverIndex", null) : null;
            return driver !== null && props.staffID === data.get(["DriverData", String(driver)], "staffID", null) ? slot : null;
        }

        // Every order so far belongs to a session or a stage that is over.
        function closeOrders() {
            var list = ordersIn(store.get());
            last = list ? newest(list) : last;
            from = from === null && !list ? null : last;
        }

        function takeOrders(list) {
            var room = (store.get() || {}).room;
            var now = room ? room.code || "" : null;
            if (now !== null && code !== null && now !== code) {
                from = null;
                last = 0;
            }
            code = now === null ? code : now;
            from = lastBefore(from, list);
            last = list ? newest(list) : last;
        }

        function earlyLine(props) {
            var slot = early ? slotOfRow(props) : null;
            var order = slot ? beforeStart(ordersIn(store.get()), from, indexOf(slot), !!(live() || {}).host_left, stage) : null;
            return order ? lineOf(order, { host: hostName() }) : null;
        }

        function redrawEarly() {
            if (early)
                early.rows.redraw();
        }

        // Beside "Car 1" and "Car 2" on the game's own set-up screens, until the session runs.
        function prepare(guest) {
            if (!guest && early) {
                early.native.remove();
                if (early.stage && early.stage.remove)
                    early.stage.remove();
                early = null;
            } else if (guest && !early) {
                var native = Native.create(std);
                early = { native: native, rows: null, stage: null };
                early.rows = native.wrap("project/components/DriverRow", "DriverRowSkin", {
                    when: function (props) { return !!earlyLine(props); },
                    // The state stands beside the car's number, the reason in the free room behind the driver's name.
                    render: function (vnode, it) {
                        var line = earlyLine(it.props);
                        // The reason is plain text here. The call only loads the letters the game's font lacks.
                        if (line.reason)
                            Kit.model.gameText(line.reason);
                        return Native.inside(vnode, "DriverRow_labelContainer", function (box) {
                            var next = Native.inside(withClass(box, "f1m-orders-box"), "DriverRow_carLabel", function (label) {
                                return Object.assign(withClass(label, "f1m-orders-car"), {
                                    children: [h("div", { className: "f1m-orders-name" }, label.children),
                                        h("div", { className: "f1m-orders-status early " + line.tone },
                                            h("div", { className: "f1m-orders-title" }, line.title + ":"),
                                            h("div", { className: "f1m-orders-word" }, line.word))]
                                });
                            });
                            return !line.reason ? next : Native.inside(next, "DriverRow_positionContainer", function (row) {
                                return Object.assign({}, row, { children: (row.children || []).concat([h("div", { key: "f1m-orders-why", className: "f1m-orders-why" }, line.reason)]) });
                            });
                        });
                    }
                });
                // The orders of a stage this game has left are over.
                early.stage = data.watch(["Weekend"], "currentStage", function (now) {
                    if (typeof now !== "number")
                        return;
                    var left = stage !== null && now !== stage;
                    stage = now;
                    if (left) {
                        closeOrders();
                        redrawEarly();
                    }
                });
            }
        }

        var known = {};
        function noticesIn(s) {
            return (s && s.notices) || [];
        }
        noticesIn(store.get()).forEach(function (n) { known[n.id] = true; });

        var unwatch = [
            store.watch(function (s) { return guestIn((s && s.room && s.live) || null); }, function (guest) {
                takeOrders(ordersIn(store.get()));
                follow(guest);
                if (!guest)
                    closeOrders();
            }),
            store.watch(function (s) { return guestBefore((s && s.room && s.live) || null); }, function (guest) {
                takeOrders(ordersIn(store.get()));
                prepare(guest);
            }),
            store.watch(noticesIn, function (list) {
                (list || []).forEach(function (n) {
                    if (known[n.id])
                        return;
                    known[n.id] = true;
                    if (on)
                        on.tracker.notice(n, Date.now());
                });
            }),
            store.watch(ordersIn, function (list) {
                takeOrders(list);
                if (on)
                    on.tracker.answers(list, Date.now());
                redrawEarly();
            }),
            store.watch(function (s) { return !!(s && s.live && s.live.host_left); }, function (gone) {
                if (on)
                    on.tracker.hostGone(gone, Date.now());
                redrawEarly();
            })
        ];
        takeOrders(ordersIn(store.get()));
        follow(guestIn(live()));
        prepare(guestBefore(live()));

        return function () {
            if (removed)
                return;
            removed = true;
            unwatch.forEach(function (fn) { fn(); });
            stop();
            prepare(false);
            release();
        };
    }

    return {
        id: "orders",
        model: {
            ORDERS: ORDERS, createTracker: createTracker, plainReason: plainReason, refusalOf: refusalOf, lineOf: lineOf,
            chosen: chosen, locked: locked, lockRows: lockRows, guestIn: guestIn, guestBefore: guestBefore, beforeStart: beforeStart, lastBefore: lastBefore,
            mapRows: mapRows, drawing: drawing, carIn: carIn
        },
        mount: mount
    };
});
