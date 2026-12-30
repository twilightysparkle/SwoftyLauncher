// A red flag in the room's race. Only the host's game asks its player for tyres and repairs and says when the race goes on,
// so the host's page tells the others' pages, and each of those says back which of its cars have a stop ordered or need none. Both
// travel as race control topics with `red_flag` in their body, which every room carries. The page's own line has the text.
define(["./place", "./native"], function (Place, Native) {
    "use strict";

    var FIA = "racecontrol.fia";
    var REPORT = "racecontrol.report";
    var STOPS = ["pit_request", "pit_call_in", "pit_cancel"];
    var BUTTON = "project/components/SimpleButton";
    var INPUT = "common/core/Input";
    var DIALOG = ".PitOptionsRedFlagModal_content";
    var SCREENS = ".StrategyView_root, .DataViewContent_root";
    var NAV = "project/utils/RaceWeekendNavigation";
    var IDS = "project/data/RaceWeekendScreens";
    var AGAIN_MS = 2000;
    // How often the game is asked for one car's pit screen before the guest is left to open it.
    var TRIES = 5;
    var TEXT_MAX = 150;
    // The race stands under the dialog and the pit screens. So many of its seconds later it runs again, whatever else is known.
    var RUNS_S = 5;
    // At a higher speed the race time this page has can be behind the flag, so it counts from this much later.
    var SETTLE_MS = 1500;
    // The same for a guest, whose game shows the host's race a little later. The host's word usually comes long before.
    var GUEST_RUNS_S = 120;

    function list(v) {
        return Array.isArray(v) ? v : [];
    }

    function number(v) {
        return typeof v === "number" && isFinite(v) ? v : null;
    }

    function seconds(at) {
        return at > 1e11 ? at / 1000 : at || 0;
    }

    function isMine(t) {
        return !!(t && (t.topic === FIA || t.topic === REPORT) && t.body && t.body.red_flag);
    }

    function meIn(live) {
        return list(live && live.members).filter(function (m) { return m.id === live.me; })[0] || null;
    }

    function plays(m) {
        return !m.spectator && typeof m.team === "number" && m.team > 0;
    }

    function racing(race) {
        var s = race && race.session;
        return s && s.inSession && (s.kind === "race" || s.kind === "sprint") ? s : null;
    }

    function running(cars) {
        return list(cars).filter(function (c) { return c && c.carId !== null && c.carId !== undefined && !c.finished && c.status !== "dnf"; });
    }

    function mark(flag, said) {
        list(said.ordered).forEach(function (car) { flag.ordered[car] = true; });
        list(said.skipped).forEach(function (car) { flag.skipped[car] = true; });
    }

    // The room's last red flag as its topics tell it: { id, on, since, raceTime, ordered: { car: true },
    // skipped: { car: true }, heard: { member: true } }.
    function flagOf(topics) {
        var flag = null;
        list(topics).filter(isMine).forEach(function (t) {
            var said = t.body.red_flag;
            if (t.topic === FIA) {
                var known = !!flag && flag.id === said.id;
                flag = { id: said.id, on: said.on === true, since: known ? flag.since : seconds(t.at), raceTime: number(said.race_time), ordered: {}, skipped: {}, heard: known ? flag.heard : {} };
                mark(flag, said);
            } else if (flag && flag.id === said.id) {
                list(said.cars).forEach(function (car) {
                    delete flag.ordered[car];
                    delete flag.skipped[car];
                });
                mark(flag, said);
                if (t.from_id)
                    flag.heard[t.from_id] = true;
            }
        });
        return flag;
    }

    // Which of `cars` have a stop the host's game took since the flag came, or had one before this player came back.
    function orderedOf(flag, cars, orders) {
        var out = {};
        cars.forEach(function (c) {
            var last = list(orders).filter(function (o) {
                return o.car === c.carId && o.state === "ok" && STOPS.indexOf(o.command) >= 0 && seconds(o.pressed_at || o.at) >= flag.since;
            }).sort(function (a, b) { return b.id - a.id; })[0];
            if (last ? last.command !== "pit_cancel" : flag.ordered[c.carId])
                out[c.carId] = true;
        });
        return out;
    }

    function names(all) {
        return all.length < 2 ? all.join("") : all.slice(0, -1).join(", ") + " and " + all[all.length - 1];
    }

    function lastName(c) {
        var d = c.driver || {};
        return d.lastName || d.fullName || "your car";
    }

    // `ready`: the cars with a stop ordered, and those that need none.
    function guestText(cars, ready) {
        var open = cars.filter(function (c) { return !ready[c.carId]; });
        if (cars.length && !open.length)
            return null;
        return "Red flag. Order tyres and repairs for " + (open.length === 1 ? lastName(open[0]) : "both cars") + " now. The race restarts without asking you.";
    }

    // One sentence for each guest who still drives, or null in a room without any.
    function hostText(flag, members, cars) {
        var there = list(members).filter(function (m) { return !m.host && plays(m) && m.connected !== false; }).map(function (m) {
            var own = running(cars).filter(function (c) { return c.teamId === m.team; });
            var ordered = own.filter(function (c) { return flag.ordered[c.carId]; }).length;
            var ready = own.filter(function (c) { return flag.ordered[c.carId] || flag.skipped[c.carId]; }).length;
            return { name: m.name || "A player", heard: !!flag.heard[m.id], cars: own.length, ready: ready, skips: ready > ordered };
        }).filter(function (g) { return g.cars > 0; });
        if (!there.length)
            return null;
        var skips = function (g) { return g.skips; };
        var done = there.filter(function (g) { return g.ready === g.cars; });
        var open = there.filter(function (g) { return g.ready < g.cars; });
        var ready = !done.length ? "" : names(done.map(function (g) { return g.name; })) +
            (done.some(skips) ? (done.length === 1 ? " is ready." : " are ready.") : done.length === 1 ? " has ordered." : " have ordered.");
        if (!open.length)
            return "Red flag. " + ready + " You can restart.";
        var all = ["Red flag."].concat(open.map(function (g) {
            // An older page of theirs says nothing back, so nothing is claimed about their orders.
            var state = g.ready ? g.ready + " of " + g.cars + " cars " + (g.skips ? "ready" : "ordered") : g.heard ? "nothing ordered yet" : "";
            return g.name + " is choosing tyres" + (state ? ": " + state : "") + ".";
        }), ready || [], "Restart when they're ready.").join(" ");
        if (all.length <= TEXT_MAX)
            return all;
        // Two rows are all the line has.
        return "Red flag. " + (open.length > 2 ? open.length + " players" : names(open.map(function (g) { return g.name; }))) +
            (open.length > 1 ? " are" : " is") + " choosing tyres. Restart when they're ready.";
    }

    var current = null;
    var pits = null;

    function mount(std, store, act) {
        if (!std.screen || std.screen.view !== "RaceWeekend" || !std.race || !std.events || !act || typeof act.topic !== "function")
            return function () { };
        var gone = false;
        var undo = [];
        // The host's: a flag its game has raised, and whether the game's own mark for it was seen since.
        var up = false;
        var seen = false;
        // The mark can outlast the flag. It counts again once it was gone.
        var spent = false;
        var here = null;
        // The flag as this page raised it and the one it ended, until the room's topics have them.
        var raised = null;
        var raisedAt = 0;
        var stood = null;
        var ended = null;
        var saying = false;
        var sayAt = 0;
        var said = null;
        // The cars this player said need no stop: { flag, cars: { car: true } }.
        var skips = { flag: null, cars: {} };
        // The game's own way to its screens, and the cars whose pit screen this flag has opened: the one the game was just
        // asked for counts once its screen is there.
        var nav = null;
        var ids = {};
        var opened = { flag: null, cars: {}, tries: {}, asked: null, at: 0 };
        var byItself = false;
        var noted = {};
        var Button = null;
        var pad = function () { return false; };

        function flag() {
            return flagOf(store.get().topics);
        }

        function send(call, done) {
            saying = true;
            sayAt = Date.now() + AGAIN_MS;
            call.then(function (r) {
                saying = false;
                if (r && r.ok) {
                    sayAt = 0;
                    done();
                }
            }, function () { saying = false; });
        }

        function announce(f, on, done) {
            send(act.topic({ topic: FIA, body: { text: on ? "Red flag" : "The race goes on", red_flag: { id: f.id, on: on, race_time: f.raceTime, ordered: Object.keys(f.ordered).map(Number), skipped: Object.keys(f.skipped).map(Number) } } }), done);
        }

        function connected(live) {
            return list(live.members).filter(function (m) { return !m.host && m.connected !== false; }).map(function (m) { return m.id; }).sort().join("|");
        }

        function host(live, s) {
            var f = flag();
            var time = s && number(s.raceTime);
            var mark = !!(s && s.redFlag);
            if (!mark)
                spent = false;
            if (mark && !up && !spent)
                up = true;
            seen = up && (seen || mark);
            var known = !!(f && f.on && s && f.id !== ended && String(f.id).indexOf(s.stageName + "-") === 0);
            if (known) {
                if (!raised)
                    stood = f.raceTime;
                raised = f;
            } else if (up && s && !raised) {
                raisedAt = Date.now();
                raised = { id: s.stageName + "-" + raisedAt, raceTime: time, ordered: {}, skipped: {} };
            }
            if (raised && Date.now() - raisedAt < SETTLE_MS)
                stood = time;
            var ran = !!raised && time !== null && stood !== null && time > stood + RUNS_S;
            if (up && (!s || ran || (seen && !mark))) {
                up = seen = false;
                spent = mark;
            }
            if (!up)
                raised = here = null;
            if (saying || Date.now() < sayAt)
                return;
            if (!up) {
                if (f && f.on && f.id !== ended)
                    announce(f, false, function () { ended = f.id; });
                return;
            }
            // Whoever comes back hears it again, with what their cars already have.
            var now = connected(live);
            if (here !== now)
                announce(raised, true, function () { here = now; });
        }

        function guestFlag(live, s) {
            var f = flag();
            if (!f || !f.on || !s || !live.race || !live.race.session || live.host_left)
                return null;
            var time = number(s.raceTime);
            return time !== null && f.raceTime !== null && time > f.raceTime + GUEST_RUNS_S ? null : f;
        }

        function own() {
            return list(std.race.cars).filter(function (c) { return c && c.isPlayer; });
        }

        // Which of a guest's own cars in the race have a stop ordered, which need none, and which are left to decide.
        function mineIn(f, live) {
            var cars = running(own());
            var ordered = orderedOf(f, cars, live.race.orders);
            var here = skips.flag === f.id ? skips.cars : {};
            var ready = {};
            var skipped = {};
            cars.forEach(function (c) {
                if (!ordered[c.carId] && (here[c.carId] || f.skipped[c.carId]))
                    skipped[c.carId] = true;
                if (ordered[c.carId] || skipped[c.carId])
                    ready[c.carId] = true;
            });
            return { cars: cars, ordered: ordered, skipped: skipped, ready: ready };
        }

        function guest(live, s) {
            var f = guestFlag(live, s);
            var now = f ? mineIn(f, live) : null;
            if (!now || !now.cars.length || saying || Date.now() < sayAt)
                return;
            var ids = now.cars.map(function (c) { return c.carId; });
            var ordered = ids.filter(function (id) { return now.ordered[id]; });
            var skipped = ids.filter(function (id) { return now.skipped[id]; });
            var last = list(store.get().topics).filter(function (t) { return isMine(t) && t.topic === FIA; }).pop();
            var key = [last.id, ids.join(), ordered.join(), skipped.join()].join("|");
            if (key === said)
                return;
            send(act.topic({ topic: REPORT, body: { id: Date.now() % 1000000, car: ids[0], lap: Math.max(0, Math.floor(number(s.lap) || 0)), kind: "other", red_flag: { id: f.id, cars: ids, ordered: ordered, skipped: skipped } } }), function () { said = key; });
        }

        // Into the launcher's trace, which a player's logs carry. Each thing once.
        function note(flag, what) {
            var line = "red flag " + flag + ": " + what;
            if (noted[line])
                return;
            noted[line] = true;
            if (typeof act.trace === "function")
                act.trace(line);
        }

        // Why no pit screen can be opened now, or null.
        function held(race) {
            if (!race || race.stands !== true)
                return "the race doesn't stand under this game";
            if (!nav || ids.PitOptions === undefined)
                return "the game's screens haven't answered";
            if (nav.get() !== ids.Race)
                return "the player is on another screen";
            if (!mayAsk())
                return "the connection's line or the chat is up";
            if (document.querySelector(DIALOG))
                return "the game's red flag dialog is up";
            var layer = Native.cover();
            return layer ? "a menu, dialog or help page of the game is up: " + Native.named(layer) : null;
        }

        function arrived() {
            if (opened.asked === null || !nav || nav.get() !== ids.PitOptions)
                return;
            opened.cars[opened.asked] = true;
            note(opened.flag, "pit screen opened for car " + opened.asked);
            opened.asked = null;
        }

        // The host's game opens the pit screen for one of its cars after the other. A guest's never does, so this does it, once
        // for each car that still waits for an order, and only from the race itself. With an older core on either side the screen
        // would stop this player's own picture until someone closes it.
        function openPits() {
            arrived();
            var waiting = open();
            if (!waiting.length)
                return;
            var flag = waiting[0].flag;
            if (opened.flag !== flag)
                opened = { flag: flag, cars: {}, tries: {}, asked: null, at: 0 };
            var left = waiting.filter(function (it) { return !opened.cars[it.car]; });
            var next = left.filter(function (it) { return (opened.tries[it.car] || 0) < TRIES; })[0];
            if (opened.asked !== null && Date.now() - opened.at < AGAIN_MS)
                return;
            var why = held(store.get().live.race);
            if (why) {
                // On a pit screen there is nothing to tell: it is where the player should be.
                if (left.length && !(nav && nav.get() === ids.PitOptions))
                    note(flag, "pit screen not opened: " + why);
                return;
            }
            left.forEach(function (it) {
                if ((opened.tries[it.car] || 0) < TRIES)
                    return;
                if (opened.asked === it.car)
                    opened.asked = null;
                note(flag, "pit screen not opened for car " + it.car + ": the game didn't switch to it in " + TRIES + " tries");
            });
            if (!next)
                return;
            var place = [1, 2].filter(function (n) { return std.game.data.get(["RaceSim", "PlayerCar" + n], "index", null) === next.car; })[0];
            if (!place) {
                note(flag, "pit screen not opened: car " + next.car + " is neither of this game's two");
                return;
            }
            opened.asked = next.car;
            opened.at = Date.now();
            opened.tries[next.car] = (opened.tries[next.car] || 0) + 1;
            byItself = true;
            nav.set(ids.PitOptions, { playerCar: place, isForcedPitting: true });
            arrived();
        }

        // Whether the pit screen that is open came by itself. One the player opens later is theirs.
        function came() {
            byItself = byItself && !!nav && nav.get() === ids.PitOptions;
            return byItself;
        }

        function look() {
            var live = store.get().live;
            var me = meIn(live);
            came();
            if (gone || !me)
                return;
            if (me.host)
                host(live, racing(std.race));
            else if (plays(me)) {
                guest(live, racing(std.race));
                openPits();
            }
        }

        function text() {
            var live = store.get().live;
            var me = meIn(live);
            var s = racing(std.race);
            if (!me || !s)
                return null;
            if (me.host) {
                var f = flag();
                return up && f && f.on ? hostText(f, live.members, std.race.cars) : null;
            }
            var told = plays(me) ? guestFlag(live, s) : null;
            var now = told ? mineIn(told, live) : null;
            return now && (now.cars.length || !own().length) ? guestText(now.cars, now.ready) : null;
        }

        // The guest's cars that still wait for an order or a word that they need none.
        function open() {
            var live = store.get().live;
            var me = meIn(live);
            var s = racing(std.race);
            var f = me && !me.host && plays(me) && s ? guestFlag(live, s) : null;
            var now = f ? mineIn(f, live) : null;
            return now ? now.cars.filter(function (c) { return !now.ready[c.carId]; }).map(function (c) { return { flag: f.id, car: c.carId, name: lastName(c) }; }) : [];
        }

        function skip(it) {
            if (skips.flag !== it.flag)
                skips = { flag: it.flag, cars: {} };
            skips.cars[it.car] = true;
            look();
        }

        // With the page's line, which a connection in trouble takes away, and not over the chat.
        function mayAsk() {
            return !Place.claimed("trouble") && !Place.chatOpen();
        }

        // Under the page's line. Only a mouse presses them, for the race's own controls have the pad, so a pad's player sees none.
        function Skips() {
            var left = Button && !pad() && mine(false) && mayAsk() ? open() : [];
            return !left.length ? null : std.h("div", { className: "f1m-mp-skips" }, left.map(function (it) {
                return std.h(Button, { key: it.car, rootClassName: "f1m-mp-skip", label: "No stop for " + it.name, focusable: false, focusOnHover: false, onSelect: function () { skip(it); } });
            }));
        }

        var engine = std.game && std.game.engine;
        if (engine && typeof engine.on === "function") {
            var shown = engine.on("ShowRedFlagModal", function () {
                if (!racing(std.race))
                    return;
                if (!up)
                    raised = here = null;
                up = true;
                seen = spent = false;
                look();
            });
            undo.push(function () {
                if (typeof shown === "function")
                    shown();
                else if (shown && shown.remove)
                    shown.remove();
            });
        }
        var polled = std.events.on("poll", look);
        undo.push(function () { polled.remove(); });
        if (store.on)
            undo.push(store.on("topic", look));
        look();
        // The game's dialog has the middle of the screen, and its pit screens have all of it.
        var mine = function (beside) {
            var has = function (what) { return typeof document !== "undefined" && !!document.querySelector(what); };
            return has(SCREENS) || has(DIALOG) !== !!beside ? null : text();
        };
        current = mine;
        pits = came;
        if (std.game && typeof std.game.require === "function" && std.game.data)
            Promise.all([std.game.require(NAV), std.game.require(IDS)]).then(function (ms) {
                if (!gone && ms[0] && typeof ms[0].set === "function" && typeof ms[0].get === "function" && ms[1] && ms[1].ScreenID) {
                    ids = ms[1].ScreenID;
                    nav = ms[0];
                }
            }, function () { /* a guest opens the pit screen as usual */ });
        if (std.ui && typeof std.ui.mount === "function" && std.game && typeof std.game.require === "function")
            Promise.all([std.game.require(BUTTON), std.game.require(INPUT)]).then(function (ms) {
                Button = !gone && ms[0] && ms[1] && typeof ms[1].getInputMethod === "function" && ms[0].SimpleButton;
                pad = function () { return ms[1].getInputMethod() === "Gamepad"; };
                if (!Button)
                    return;
                var shownSkips = std.ui.mount("raceweekend.top", Skips, {}, { every: 500 });
                undo.push(function () { shownSkips.remove(); });
            }, function () { /* without the game's button a guest still orders as usual */ });

        return function () {
            gone = true;
            if (current === mine) {
                current = null;
                pits = null;
            }
            undo.forEach(function (f) { f(); });
        };
    }

    return {
        id: "redflag", mount: mount, isMine: isMine,
        cameByItself: function () { return !!pits && pits(); },
        text: function (beside) { return current ? current(beside) : null; },
        model: { flagOf: flagOf, orderedOf: orderedOf, guestText: guestText, hostText: hostText }
    };
});
