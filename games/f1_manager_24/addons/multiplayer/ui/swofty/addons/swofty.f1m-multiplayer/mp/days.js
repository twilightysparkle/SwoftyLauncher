// The game's Continue button as the room's ready button. Everything it says stands in the button's own two rows, also
// who is missing and the moment when the last player is ready; nothing is drawn beside it. Only the props of its vnode
// change while a room is live, and any error gives the stock button back.
define(["./kit", "./motion", "./native", "./words"], function (Kit, Motion, Native, Words) {
    "use strict";

    var CONTAINER = "project/components/ContinueButtonContainer";
    var PANEL = "project/modules/teamManagement/TimeProgressionPanel";
    var DATA = "common/core/DataStore";
    var ENGINE = "common/core/Engine";
    var ICON = "../../img/icons/";
    var CONTINUE = 3;
    var STOP = 4;
    var TO_WEEKEND = 42;
    var TARGETS = 5;
    var SPONSORS = 15;
    var SPONSOR_PAGE = "SponsorshipSelection";
    var SPECTATOR_TEAM = -1;
    var ANSWER_MS = 8000;
    var SAID_MS = 6000;
    var HINT_MS = 4000;
    var MOMENT_MS = 1400;
    // By the game's advance type. The press stays the game's own: it opens the screen that settles it.
    var BLOCKERS = {
        1: ["Answer a mail", "The days wait for your answer"],
        2: ["Read a mail", "The days wait until you've read it"],
        5: ["Set your race targets", "Then the race weekend can start"],
        6: ["Sign a driver", "Your team has an empty seat"],
        7: ["Hire a technical chief", "Your team can't go on without one"],
        8: ["Hire a head of aerodynamics", "Your team can't go on without one"],
        9: ["Hire a race engineer", "Your team can't go on without one"],
        10: ["Hire a sporting director", "Your team can't go on without one"],
        11: ["Check your car's parts", "A part is missing or failed inspection"],
        13: ["Go to the new season", "This season is over"],
        14: ["Plan pit crew training", "The days wait for your plan"],
        15: ["Choose your sponsors", "The deals have to be signed today"],
        16: ["Plan sponsor activities", "The days wait for your plan"]
    };

    function list(v) {
        return Array.isArray(v) ? v : [];
    }

    function silent(state) {
        return /isn't answering/.test(String((state && state.error) || ""));
    }

    // The part of the room's state this lane draws, or null without a live room.
    function select(state) {
        var live = state && state.room && state.live;
        if (!live)
            return null;
        var day = live.day || null;
        // The newest word about the host: after a while without them the core lets a guest's game go on by itself.
        var told = list(state.notices).concat(list(live.notices)).filter(function (n) { return n && n.kind === "host"; })
            .reduce(function (newest, n) { return newest && Number(newest.at) >= Number(n.at) ? newest : n; }, null);
        var stuck = list(live.notices).filter(function (n) { return n.kind === "stuck"; });
        return {
            silent: silent(state),
            link: state.link ? state.link.state || null : null,
            me: live.me,
            members: list(live.members).map(function (m) {
                return { id: m.id, name: m.name, host: !!m.host, connected: m.connected !== false, ready: !!m.ready, blocked: !!m.blocked,
                    where: m.where || null, step: m.step || null, career: m.career || null, spectator: m.spectator === true || m.team === SPECTATOR_TEAM };
            }),
            day: day && { date: day.date || null, advancing: !!day.advancing, waiting: list(day.waiting_for), auto: day.auto || null, entering: day.entering || null,
                keeps: day.keeps_sponsors === true },
            hostLeft: !!live.host_left,
            alone: !!live.host_left && !!told && /continue works/i.test(String(told.text || "")),
            notLive: live.not_live || null,
            loading: live.not_live_kind === "importing" || live.not_live_kind === "joining",
            importing: live.not_live_kind === "importing",
            blocked: live.blocked || null,
            paused: live.paused || null,
            racing: !!live.race,
            stuck: stuck.length ? stuck[stuck.length - 1].text : null
        };
    }

    function person(view, id) {
        return view.members.filter(function (m) { return m.id === id; })[0] || null;
    }

    function hostOf(view) {
        return view.members.filter(function (m) { return m.host; })[0] || null;
    }

    function missing(view) {
        var ids = view.day ? view.day.waiting : [];
        return view.members.filter(function (m) { return m.id !== view.me && !m.spectator && ids.indexOf(m.id) >= 0; });
    }

    // How many of the players are ready, for every player the same. Nothing for a player alone in the room.
    function count(view, pending) {
        var players = view.members.filter(function (m) { return !m.spectator; });
        if (players.length < 2)
            return null;
        var ready = players.filter(function (m) { return pending && m.id === view.me ? pending.want : m.ready; });
        return ready.length + " of " + players.length;
    }

    function autoLeft(view, now) {
        var auto = view.day && view.day.auto;
        if (!auto || typeof auto.at_ms !== "number")
            return null;
        var left = Math.ceil((auto.at_ms - now) / 1000);
        return left > 0 ? left : null;
    }

    // Who the room waits for, as the button's second row. The connection line explains a pause and a host who left;
    // nothing here says it again.
    function waits(view, now) {
        if (!view.day || view.racing || view.day.advancing || view.paused || view.hostLeft || view.notLive)
            return null;
        var left = autoLeft(view, now);
        var going = left === null ? [] : view.members.filter(function (m) { return list(view.day.auto.without).indexOf(m.id) >= 0; });
        if (going.length)
            return { text: Words.row("Going on without ", going, " in " + left + " s"), left: left };
        var people = missing(view);
        var me = person(view, view.me);
        return people.length ? { text: Words.waiting(people, !!(me && me.host)), left: null } : null;
    }

    // A text with a player's name in it, for the game's button: never read as one of the game's text keys, and kit loads
    // the game's font for its letters.
    function plainText(text) {
        return Kit.model && Kit.model.gameText ? Kit.model.gameText(text) : text;
    }

    function hold(label, sub, press) {
        return { mode: "hold", label: label, sub: sub, press: press || "none" };
    }

    // What the button is right now. `i`: view (from select), advance (the game's advance type), running (the game's own
    // days are running), pending ({ want, at }), said (a refusal to show), now. null leaves the game's button alone.
    function decide(i) {
        var v = i.view;
        if (!v)
            return null;
        var me = person(v, v.me);
        var plain = i.advance === CONTINUE || i.advance === STOP;
        var toWeekend = i.advance === TO_WEEKEND;
        if (v.silent || v.link === "closed") {
            if (!plain)
                return null;
            return hold("Continue", v.link === "closed" ? "The room is closed" : "Not connected", "game");
        }
        if (v.alone)
            return null;
        var days = (v.day && v.day.advancing) || i.running;
        // The core takes the press of a player the list doesn't have yet.
        if (!me && !days)
            return plain ? { mode: "turn", label: "I'm ready", sub: null, press: "game" } : toWeekend ? { mode: "stock", label: null, sub: null, press: "stock" } : null;
        var wait = waits(v, i.now);
        if (me && me.spectator)
            return { mode: "watch", label: v.racing ? "Race weekend" : "Watching", sub: wait ? wait.text : v.racing ? "The days go on after it" : "The days run when the players are ready", press: "none", left: wait ? wait.left : null };
        if (i.moment)
            return { mode: "ready", label: "Everyone is ready", sub: "The days go on", press: "hold" };
        // The core keeps every press on Stop in a room, so the game's own days show the same, whoever started them.
        if (days)
            return { mode: "run", label: "Days are running", sub: "For everyone in the room", press: "none" };
        var into = !v.racing && !v.hostLeft && v.day ? Words.entering(v.day.entering, me, hostOf(v), v.members) : null;
        if (into && !(into.open && BLOCKERS[i.advance]))
            return into.open ? { mode: "stock", label: into.label, sub: into.sub, press: "stock" } : hold(into.label, into.sub);
        var ready = i.pending ? i.pending.want : me.ready;
        var keeps = i.advance === SPONSORS && !!v.day && v.day.keeps && !v.racing && !v.hostLeft && !v.notLive && !v.blocked;
        if (BLOCKERS[i.advance] && !(keeps && (ready || i.looked)))
            return { mode: "blocker", label: BLOCKERS[i.advance][0], sub: BLOCKERS[i.advance][1], press: "stock" };
        var counted = count(v, i.pending);
        var weekend = toWeekend && !!v.day && !v.racing && !(v.loading && !me.host);
        var takes = !me.host && (v.loading || me.career === "loading");
        var settling = toWeekend && (takes || (!v.racing && (v.loading || !v.day)));
        var host = hostOf(v);
        if (toWeekend && v.racing && !me.host && !v.hostLeft && !takes)
            return { mode: "stock", label: host && Words.fit(Words.TITLE_ROW, ["Join " + host.name, "Join the host"]), sub: "The race weekend is on", press: "stock" };
        if (!plain && !settling && !weekend && !keeps)
            return null;
        var forHost = Words.forHost(host);
        if (v.hostLeft)
            return hold(forHost, "Not connected");
        // The room holds no day for a game that isn't in it, so the way into the weekend stays open.
        if (weekend && (v.blocked || (v.notLive && !v.loading)))
            return { mode: "stock", label: null, sub: v.blocked ? "Can't play in this room" : "Not live yet", press: "stock" };
        if (v.blocked)
            return hold("Can't play", "");
        if (v.notLive || takes)
            return takes ? hold(v.importing || me.career === "loading" ? Words.loading(host) : forHost, counted ? counted + " ready" : "") : hold("Waiting for the room", "Not live yet");
        if (!v.day)
            return v.racing ? hold("Race weekend", "The days go on after it") : hold("Waiting for the room", "");
        if (!v.day.date)
            return hold("The room is starting", v.stuck || "Continue works once everyone's game is in", "game");
        if (v.racing)
            return hold("Race weekend", "The days go on after it");
        var out = ready
            ? { mode: "ready", label: counted ? "Ready, " + counted : "Ready", sub: wait ? wait.text : v.paused ? "" : "Everyone is ready", press: "unready" }
            : { mode: "turn", label: counted ? "I'm ready, " + counted : "I'm ready", sub: wait && wait.left !== null ? wait.text : null, press: "ready" };
        out.left = wait ? wait.left : null;
        if (!ready && !v.members.some(function (m) { return m.id !== me.id && !m.spectator; }))
            out.label = null;
        else if (!ready && !wait && !v.paused && v.day.waiting.indexOf(me.id) >= 0)
            out.sub = "Everyone else is ready";
        // Into a weekend the press stays the game's: the core turns it into "ready" until the room goes in together.
        if (weekend && !ready) {
            out.press = "stock";
            if (out.label && !out.sub)
                out.sub = "To the race weekend";
        }
        if (keeps && !ready)
            Object.assign(out, { label: "Keep the current sponsors", sub: "Your choice is still open" });
        if (v.link === "down")
            out.sub = "Reconnecting";
        if (i.said)
            out.sub = i.said;
        return out;
    }

    // The press into the race weekend that the room asks this page for, once for each time. Kept here and not in a mount,
    // which goes with every short gap in the room.
    var wentIn = null;
    var goes = {
        due: function (view) {
            var e = view && view.day && !view.racing && view.day.entering;
            return !!e && e.step === "you" && e.go === true && e.id !== wentIn;
        },
        done: function (view) { wentIn = view.day.entering.id; },
        // Whether both cars have the race targets their player chose.
        targets: function (data) {
            var race = data && data.getValue(["Races"], "nextRaceID");
            return race !== undefined && race !== null && [1, 2].every(function (car) {
                var chosen = data.getValue(["Sponsorship", "SelectedRaceBonuses", String(car), String(race)], "difficulty");
                return typeof chosen === "number" && chosen >= 0;
            });
        }
    };

    // Whether the shared moment plays for this change, once for each day.
    function moment(memory, view) {
        var day = view && view.day;
        if (!day || !day.date)
            return { date: null, ready: false, advancing: false, played: memory ? memory.played : null, play: false };
        var me = person(view, view.me);
        var started = !!memory && memory.date === day.date && day.advancing && !memory.advancing;
        var missed = !!memory && !!memory.date && memory.date !== day.date && memory.ready && !memory.advancing;
        var of = missed ? memory.date : day.date;
        var play = (started || missed) && memory.played !== of;
        return { date: day.date, ready: !!(me && me.ready), advancing: day.advancing, played: play ? of : memory ? memory.played : null, play: play };
    }

    function settled(pending, view, now) {
        if (!pending)
            return "none";
        var me = view && person(view, view.me);
        if (!me || !view.day || view.day.advancing || me.ready === pending.want || view.day.date !== pending.date)
            return "done";
        return now - pending.at >= ANSWER_MS ? "late" : "open";
    }

    function find(vnode, test) {
        if (!vnode || typeof vnode !== "object")
            return null;
        if (test(vnode))
            return vnode;
        var kids = list(vnode.children);
        for (var i = 0; i < kids.length; i++) {
            var hit = find(kids[i], test);
            if (hit)
                return hit;
        }
        return null;
    }

    function attr(vnode, name) {
        return vnode.attributes ? vnode.attributes[name] : undefined;
    }

    function isButton(vnode) {
        return typeof vnode.nodeName === "function" && attr(vnode, "advanceType") !== undefined && attr(vnode, "manualFocusKey") !== undefined;
    }

    function change(vnode, test, fn) {
        if (!vnode || typeof vnode !== "object")
            return vnode;
        if (test(vnode))
            return fn(vnode);
        var kids = list(vnode.children);
        for (var i = 0; i < kids.length; i++) {
            var next = change(kids[i], test, fn);
            if (next !== kids[i])
                return Native.rebuild(vnode, vnode.attributes, kids.slice(0, i).concat([next], kids.slice(i + 1)));
        }
        return vnode;
    }

    function mount(std, store, act) {
        // The race weekend's Continue belongs to waiting.js, and what this asks of the game draws the whole career page.
        if (!std.screen || std.screen.view !== "TeamManagement")
            return function () { };
        var gone = false;
        var native = Native.create(std);
        var wraps = [];
        var drawn = null;
        var game = {};
        var view = select(store.get());
        var memory = moment(null, view);
        var pending = null;
        var said = null;
        var timers = {};
        var together = false;
        // The sponsors' page was open and left again without a choice.
        var looked = false;
        // The entry for which the race targets were opened again, and what the game's own button does now.
        var opened = null;
        var stockPress = null;
        var release = Kit.use(std);

        function safely(what, fn) {
            try {
                return fn();
            }
            catch (e) {
                std.log.error("days: " + what, e);
                return undefined;
            }
        }

        function clear(name) {
            if (timers[name])
                clearTimeout(timers[name]);
            timers[name] = null;
        }

        function later(name, ms, fn) {
            clear(name);
            timers[name] = setTimeout(function () {
                timers[name] = null;
                if (!gone)
                    safely(name, fn);
            }, ms);
        }

        function redraw() {
            wraps.forEach(function (w) { w.redraw(); });
        }

        function running() {
            return !!(game.data && game.data.getValue(["MainHud"], "advancing"));
        }

        // Also before the room's live part is there: a press the core kept would leave the game's button on Stop.
        function inRoom() {
            var state = store.get();
            return !!(view || (state && state.room));
        }

        function say(text, ms) {
            said = text;
            later("said", ms || SAID_MS, function () { said = null; redraw(); });
            redraw();
        }

        function toGame() {
            if (game.engine && typeof game.engine.sendEvent === "function")
                game.engine.sendEvent("AdvanceToNextEvent");
        }

        // Only where the game's next step is the weekend. While the race targets are asked for again, the page with them is
        // opened if they are all there still, and module targets confirms them.
        function goIn() {
            if (gone || !game.data || !goes.due(view))
                return;
            var next = game.data.getValue(["Calendar", "NextEvent"], "advanceType");
            if (next === TO_WEEKEND) {
                goes.done(view);
                if (std.log.info)
                    std.log.info("days: into the race weekend with the room");
                toGame();
            }
            else if (next === TARGETS && opened !== view.day.entering.id && drawn && drawn.base && stockPress && goes.targets(game.data)) {
                opened = view.day.entering.id;
                stockPress();
            }
        }

        function expect(want) {
            pending = { want: want, at: Date.now(), date: view && view.day ? view.day.date : null };
            said = null;
            later("answer", ANSWER_MS + 50, check);
        }

        function check() {
            var how = settled(pending, view, Date.now());
            if (how !== "done" && how !== "late")
                return;
            pending = null;
            clear("answer");
            if (how === "late")
                say("The room didn't answer. Press again");
            else
                redraw();
        }

        function lost(reason) {
            return /isn't answering|not connected/.test(String(reason || ""));
        }

        function ask(want) {
            expect(want);
            if (!want)
                redraw();
            if (want) {
                say("Press again if you're not done", HINT_MS);
                celebrate();
            }
            var mine = pending;
            Promise.resolve().then(function () { return act.ready({ ready: want }); }).then(null, function (e) {
                return { ok: false, reason: (e && e.message) || "" };
            }).then(function (r) {
                if (gone || (r && r.ok) || pending !== mine)
                    return;
                if (want && lost(r && r.reason))
                    return toGame();
                pending = null;
                clear("answer");
                say((r && r.reason) || "The room refused it");
            });
        }

        function celebrate() {
            var el = drawn && drawn.base && drawn.base.querySelector ? drawn.base.querySelector(".ContinueButton_root") : null;
            if (el)
                Motion.enter(el, "ready", { sound: false });
        }

        function sponsorPage(at) {
            looked = looked || at.previous === SPONSOR_PAGE;
            if (at.name === SPONSOR_PAGE)
                looked = false;
            redraw();
        }

        function press(how, stock, self) {
            if (how === "ready" || how === "unready")
                return function () {
                    if (how === "unready")
                        looked = false;
                    ask(how === "ready");
                };
            if (how === "game")
                return function () { toGame(); };
            if (how === "stock")
                return function (data) {
                    if (self.state.isAdvancing && !running())
                        self.setState({ isAdvancing: false });
                    return stock(data);
                };
            return function () { };
        }

        function dress(self, state, tree) {
            var advance = state.advanceType;
            var d = decide({ view: view, advance: advance, running: running(), pending: pending, said: said, moment: together, looked: looked, now: Date.now() });
            if (!d)
                return tree;
            var button = find(tree, isButton);
            if (!button)
                return tree;
            var a = Object.assign({}, button.attributes);
            var given = button.attributes;
            stockPress = function () { return given.onSelect(given.userData); };
            if (goes.due(view))
                Promise.resolve().then(function () { safely("the way into the weekend", goIn); });
            var keep = d.mode === "turn" && a.disabled;
            if (!keep) {
                var stock = a.onSelect;
                if (d.label)
                    a.label = plainText(d.label);
                if (d.sub !== null)
                    a.subLabel = plainText(d.sub);
                a.onSelect = press(d.press, stock, self);
                if (d.mode === "ready") {
                    a.icon = ICON + "continueCheckmark.svg";
                    a.disabled = false;
                }
                if (d.mode === "run")
                    a.icon = ICON + "continueCalendar.svg";
                if (d.press === "none")
                    a.disabled = true;
                a.modifiers = Kit.cls(a.modifiers, "f1m-days", "f1m-days-" + d.mode, d.press === "none" && "f1m-days-still");
            }
            if (typeof d.left === "number")
                later("second", 1000, redraw);
            return change(tree, isButton, function (v) { return Native.rebuild(v, a, v.children); });
        }

        function wrapGame() {
            // The game's own isAdvancing can stick when a held press starts no day; the data store has the real one.
            wraps.push(native.wrap(CONTAINER, "ContinueButtonContainer", {
                inner: true,
                when: function () { return inRoom(); },
                state: function (state) { return Object.assign(state, { isAdvancing: running() }); },
                render: function (tree, at) {
                    drawn = at.self;
                    return dress(at.self, at.self.state, tree);
                }
            }));
            // While days run in a room the core keeps every press, so the calendar's Stop would do nothing.
            wraps.push(native.wrap(PANEL, "TimeProgressionPanel", {
                when: function () { return !!(view && !view.silent && !view.alone && view.link !== "closed" && ((view.day && view.day.advancing) || running())); },
                render: function (tree) {
                    return change(tree, isButton, function (v) {
                        return Native.rebuild(v, Object.assign({}, v.attributes, { label: "Days are running", subLabel: "For everyone in the room", disabled: true }), v.children);
                    });
                }
            }));
        }

        function playMoment() {
            together = true;
            said = null;
            celebrate();
            later("moment", MOMENT_MS, function () { together = false; redraw(); });
        }

        function changed(next) {
            view = next;
            memory = moment(memory, view);
            if (memory.play)
                safely("the moment", playMoment);
            check();
            redraw();
            safely("the way into the weekend", goIn);
        }

        var unwatch = store.watch(select, function (next) {
            if (!gone)
                safely("a room change", function () { changed(next); });
        });
        // A press on another of the game's buttons, or on the controller, reaches the room through the core.
        var heard = std.flow && std.flow.onContinue ? std.flow.onContinue(function () {
            var me = view && person(view, view.me);
            if (gone || pending || !me || me.spectator || me.ready || !view.day || view.day.advancing)
                return;
            expect(true);
            redraw();
        }) : null;

        if (std.game && typeof std.game.require === "function")
            Promise.all([DATA, ENGINE].map(function (id) {
                return std.game.require(id).then(null, function () { return null; });
            })).then(function (m) {
                if (gone)
                    return;
                game.data = m[0];
                game.engine = m[1];
                wrapGame();
                native.watchScreen(sponsorPage);
                safely("the way into the weekend", goIn);
            });

        return function () {
            if (gone)
                return;
            gone = true;
            if (typeof unwatch === "function")
                unwatch();
            if (heard && typeof heard.remove === "function")
                heard.remove();
            Object.keys(timers).forEach(clear);
            var now = safely("the game's state", running);
            safely("the game's button", function () {
                if (drawn && drawn.base && drawn.state.isAdvancing && !now)
                    drawn.setState({ isAdvancing: false });
            });
            native.remove();
            drawn = null;
            release();
        };
    }

    return {
        id: "days",
        model: { BLOCKERS: BLOCKERS, select: select, decide: decide, missing: missing, moment: moment, settled: settled, count: count, person: person, hostOf: hostOf, waits: waits },
        goes: goes,
        mount: mount
    };
});
