// The game's "Session options" page in a room. The host chooses there for everyone; a guest's game follows with the page's own
// "Manage session" and waits calmly until then. The host's page tells the others' pages what it chose, as a race control topic
// with `weekend` in its body, which every room carries. Without that word (an older page) the open session start tells it.
// On the set-up page the start is the player's, until the host's session runs: then the page counts down and presses it.
define(["./kit", "./native", "./waiting", "./words"], function (Kit, Native, Waiting, Words) {
    "use strict";

    var PAGE = "project/modules/raceWeekend/simulatingSessions/SessionOptions";
    var NAME = "SessionOptions";
    var SETUP_PAGE = "project/modules/raceWeekend/PreSessionView";
    var SETUP = "PreSession";
    var FIA = "racecontrol.fia";
    var MANAGE = "manage";
    var SIMULATE = "simulate";
    // What the host's screen says of the choice; any other screen leaves it as it was.
    var CHOSEN = { PreSession: MANAGE, SimulatingSessions: SIMULATE };
    var OPEN = /^(SessionOptions|SessionOverview(PostPractice|DriverGoals|PreRace)?|IntroView|Race|PostSession.*)$/;
    // The cases of `not_live` in which this game still goes on with the host's; in any other one the page is the game's own.
    var FOLLOWS = ["behind", "importing", "elsewhere", "no_order", "grid", "practice", "unfinished"];
    // The host's career is still to open here, and doesn't once the set-up is touched.
    var CAREER_FIRST = ["grid", "practice", "no_order", "unfinished"];
    // The game takes no choice in the first half second of the page.
    var ENTER_MS = 700;
    // How long the game gets to leave the page after that. Then the page's buttons are the player's again: another press of
    // ours could take a session that is already on its way one step too far.
    var LEAVE_MS = 4000;
    // An older room brings no career to a guest who is behind: then simulating is the only way on.
    var STRANDED_MS = 60000;
    var RETRY_MS = 3000;
    var JOIN_S = 10;
    var TUTORIAL_LAYER = 9;
    var TOAST_LAYER = 12;
    var RACES = [9, 12];
    // Only one of the two cars may be left in these.
    var KNOCKOUT = [6, 7, 15, 16];
    // The places module here tells for a host whose game is in the race weekend, or on its way.
    var IN_WEEKEND = ["weekend", "results", "loading"];
    var model = Waiting.model;

    function list(v) {
        return Array.isArray(v) ? v : [];
    }

    // The host's last word on its session: { id, stage, choice }, or null.
    function wordOf(topics) {
        var last = list(topics).filter(function (t) { return t && t.topic === FIA && t.body && t.body.weekend; }).pop();
        var w = last && last.body.weekend;
        return w && typeof w === "object" ? { id: String(w.id), stage: model.stageOf(w.stage), choice: w.choice === MANAGE || w.choice === SIMULATE ? w.choice : null } : null;
    }

    function pickState(state) {
        var picked = model.pickState(state);
        if (!picked || !picked.live)
            return picked;
        var race = state.live.race;
        var host = list(state.live.members).filter(function (m) { return m && m.host; })[0] || {};
        return Object.assign(picked, {
            code: (state.room && state.room.code) || null,
            kind: state.live.not_live_kind || null,
            hostStep: host.step || null,
            hostAt: race ? model.stageOf(race.stage) : null,
            stale: !!race && race.frames_stale === true,
            hostPlace: host.where || null,
            word: wordOf(state.topics)
        });
    }

    function isGuest(state) {
        var live = state && state.room && state.live;
        var me = live ? list(live.members).filter(function (m) { return m.id === live.me; })[0] : null;
        return !!me && !me.host;
    }

    // What the page is for this player, or null to leave it to the game: { text, enter, stranded }. `enter` names the host's
    // choice to follow; a new one is followed again. ctx as in module waiting.
    function scene(state, ctx) {
        if (ctx.screen !== NAME || !isGuest(state) || model.linkOnly(state, ctx))
            return null;
        var r = model.read(state, ctx);
        if (!r || r.stage === null || model.cannotRace(r.me))
            return null;
        var name = model.stageName(r.stage);
        var say = function (text, more) { return Object.assign({ text: text, enter: null, stranded: false }, more); };
        if (r.live.host_left)
            return state.alone ? null : say("Waiting for " + r.hostName + " to come back");
        if (r.live.not_live && FOLLOWS.indexOf(state.kind) < 0)
            return null;
        if (state.kind === "importing")
            return say("Loading " + r.hostName + "'s career");
        var follow = r.race && r.race.follow;
        if (follow && !r.gate)
            return say(follow.step === "loading" ? "Loading " + r.hostName + "'s career" : "Waiting for " + r.hostName + ". The career comes by itself");
        var gate = r.gate ? model.stageOf(r.gate.session) : null;
        var runs = !r.gate && !!r.race && r.race.in_session !== false ? r.hostStage : null;
        var at = gate || runs || state.hostAt;
        var far = at ? model.compare(ctx.order, at, r.stage) : null;
        if (state.kind === "behind" || far > 0)
            return say(far > 0 ? r.hostName + " is in " + model.stageName(at) : "Waiting for " + r.hostName, { stranded: !!(gate || runs) });
        if (gate === r.stage || (r.gate && gate === null))
            return say("Joining " + name, { enter: "start" });
        if (runs === r.stage)
            return say("Joining " + name, { enter: "session" });
        // Back in the career, the host has to come into the weekend first, and what it chose there before counts no more.
        if (state.hostPlace && IN_WEEKEND.indexOf(state.hostPlace) < 0)
            return say("Waiting for " + r.hostName + " to enter the race weekend");
        var word = state.word && state.word.stage === r.stage ? state.word : null;
        if (word && word.choice === SIMULATE)
            return say(r.hostName + " is simulating " + name);
        if (word && word.choice === MANAGE && CAREER_FIRST.indexOf(state.kind) < 0)
            return say("Joining " + name, { enter: "choice " + word.id });
        var asked = model.guestVote(r);
        if (asked)
            return say(asked.subLabel, { vote: asked.disabled ? null : { label: asked.label, vote: asked.vote, to: r.race.choice.to } });
        if (state.hostStep === "options")
            return say(r.hostName + " is choosing: manage or simulate " + name);
        return say(state.hostStep === "setup" ? r.hostName + " is setting up for " + name : "Waiting for " + r.hostName + " to start " + name);
    }

    // Whether the host's session of this stage runs. null: the room doesn't say right now.
    function runsHere(state, ctx) {
        if (!state || !state.live)
            return null;
        var r = model.read(state, ctx);
        return !!r && !r.gate && r.ahead === 0;
    }

    // Whether this guest's game could go into the host's running session by its own start right now.
    function joins(state, ctx) {
        if (ctx.screen !== SETUP || !isGuest(state) || model.linkOnly(state, ctx) || ctx.kept || !runsHere(state, ctx))
            return false;
        var r = model.read(state, ctx);
        var link = state.link && state.link.state;
        return !r.live.not_live && !r.live.host_left && !r.live.paused && !state.stale && link !== "down" && link !== "connecting" && !model.cannotRace(r.me);
    }

    function known(v) {
        return typeof v === "number" && v >= 0;
    }

    // Whether both cars have all the game itself wants for a start, read where its set-up page reads it. Anything unknown
    // counts as missing, and so does the page's question about a grid penalty, which only the player can answer.
    function complete(data, stage) {
        var cars = [1, 2].map(function (n) {
            if (data.get(["Parts"], "missingPartsCar" + n, null) !== false || data.get(["Parts"], "powertrainPartViolatesPenaltyCar" + n, null) !== false)
                return null;
            var car = ["RaceSim", "PlayerCar" + n];
            var id = data.get(car, "index", null);
            var driver = data.get(car, "driverIndex", null);
            if (!known(id) || !known(driver) || data.get(["DriverData", String(driver)], "driverInjured", false) === true)
                return false;
            if (RACES.indexOf(stage) < 0)
                return known(data.get(["Weekend", "TyreSets", String(id)], "activeTyreSet", null));
            var plans = ["RaceSim", "CarStrategies", String(id)];
            var plan = data.get(plans, "currentSelectedStrategy", null);
            return plan !== null && known(data.get(plans.concat(String(plan), "Current", "Stints", "0"), "tyreType", null));
        });
        if (cars.indexOf(null) >= 0)
            return false;
        return KNOCKOUT.indexOf(stage) >= 0 ? cars.indexOf(true) >= 0 : cars.indexOf(false) < 0;
    }

    // Whether a question, a menu or a list of the game is open. Its tutorial and its toasts have a layer all the time they
    // are on, so the first only counts while it says something and the second never.
    function asks() {
        var box = typeof document === "undefined" ? null : document.getElementsByClassName("LayerCollection")[0];
        return Array.prototype.some.call(box ? box.children : [], function (layer) {
            var p = Number(layer.getAttribute("layerPriority"));
            return p === TUTORIAL_LAYER ? layer.getElementsByClassName("commsActive").length > 0 : p !== TOAST_LAYER;
        });
    }

    // The host's choice as its screens tell it.
    function chosen(before, screen) {
        return CHOSEN[screen] || (OPEN.test(String(screen || "")) ? null : before);
    }

    function wordText(host, stage, choice) {
        var name = model.stageName(stage);
        return choice === MANAGE ? host + " sets up for " + name : choice === SIMULATE ? host + " simulates " + name : "The next session is " + name;
    }

    // The page's three ways to simulate, by what they do once their question is answered.
    var SIMULATES = ["onConfirmQuickSim", "onConfirmSimEvent", "onConfirmSimToRace"];

    // How far one of them goes: a stage, or null for this session only. "To the race" stops at the sprint before it.
    function reaches(how, stage, order, target) {
        if (how === "onConfirmQuickSim")
            return null;
        if (how === "onConfirmSimEvent")
            return typeof target === "number" ? target : null;
        var sprint = model.compare(order, stage, 12);
        return sprint !== null && sprint < 0 ? 12 : 9;
    }

    // What the host's page is while the room votes on simulating, or null: { text, count, go, id, to }.
    function hostVote(state, ctx) {
        if (ctx.screen !== NAME || !state || !state.live || model.linkOnly(state, ctx))
            return null;
        var r = model.read(state, ctx);
        var v = r && r.isHost && !r.gate ? model.vote(r) : null;
        if (!v || !v.host)
            return null;
        return { id: v.id, to: v.to, go: v.decided && v.go, decided: v.decided, text: v.decided || !v.missing.length ? "Simulating " + v.what
            : "Simulate " + v.what + ", " + v.yes + " of " + v.of + ". " + Words.waiting(v.missing, true) };
    }

    // The game's row of buttons, found by what the page gives it.
    function change(tree, fn) {
        return Native.inside(tree, "SessionOptions_content", function (box) {
            var kids = Array.prototype.slice.call(box.children || []);
            var i = kids.findIndex(function (k) { return !!(k && k.attributes && typeof k.attributes.showGoToDialog === "function"); });
            if (i < 0)
                throw new Error("the page has no buttons we know");
            kids[i] = fn(kids[i]);
            return Native.rebuild(box, box.attributes, kids);
        });
    }

    // The session he wants to start himself: { stage, code }. Kept here and not in the mount, which goes with every short gap in
    // the room.
    var declined = null;
    // The vote whose simulation the host's page has started.
    var simulated = null;

    function mount(std, store, act) {
        if (!std.screen || std.screen.view !== "RaceWeekend" || !std.game || !std.game.require)
            return function () { };
        var gone = false;
        var native = Native.create(std);
        var releaseKit = typeof Kit.use === "function" ? Kit.use(std) : null;
        var data = std.game.data || null;
        var stage = data ? data.get(["Weekend"], "currentStage", null) : null;
        var order = data ? data.get(["Weekend"], "weekendStageOrder", null) : null;
        var screen = "";
        var state = null;
        var page = null;
        var shown = null;
        var drawn = "";
        var followed = {};
        var enterTimer = null;
        var strandedTimer = null;
        var stranded = false;
        var choice = null;
        var word = "";
        var toldOf = "";
        var wordId = "";
        var retry = null;
        var setup = null;
        var joinAt = 0;
        var joinTimer = null;
        // His own press is on its way: the page stays a moment after the game took it.
        var went = false;
        // The host's vote on simulating, and the answers the room still owes.
        var voting = null;
        var asking = false;

        function context() {
            return { view: "RaceWeekend", screen: screen, raceView: false, stage: stage, order: order, kept: !!(std.gate && std.gate.kept), silent: !!(state && state.silent) };
        }

        // Followed once already and back on this page by his own Back: the way in is his, simulating stays the host's.
        function returned() {
            return !!shown && !!shown.enter && followed[shown.enter] === stage && !enterTimer;
        }

        function note(what) {
            if (std.log && std.log.info)
                std.log.info("options: " + what);
        }

        function enter() {
            enterTimer = null;
            var c = page;
            if (gone || !shown || !shown.enter || screen !== NAME || !c || typeof c.onConfirmGoTo !== "function")
                return look();
            followed[shown.enter] = stage;
            note("Manage session pressed for the player, " + model.stageName(stage) + ", " + shown.enter);
            enterTimer = setTimeout(function () {
                enterTimer = null;
                note("the game is still on the page, its buttons are the player's again");
                look();
            }, LEAVE_MS);
            // What the page itself does once its "Manage session" question is answered and closed.
            c.onConfirmGoTo(true);
        }

        function forget() {
            clearTimeout(enterTimer);
            enterTimer = null;
        }

        function look() {
            if (gone)
                return;
            lookJoin();
            lookVote();
            var before = shown;
            shown = scene(state, context());
            if (!shown || !shown.stranded) {
                clearTimeout(strandedTimer);
                strandedTimer = null;
                stranded = false;
            } else if (!strandedTimer && !stranded)
                strandedTimer = setTimeout(function () { strandedTimer = null; stranded = true; look(); }, STRANDED_MS);
            if (stranded)
                shown = null;
            if (!shown || !shown.enter || (before && before.enter !== shown.enter))
                forget();
            if (shown && shown.enter && !enterTimer && followed[shown.enter] !== stage)
                enterTimer = setTimeout(enter, ENTER_MS);
            // A question about simulating that was open before this page was ours must not be answered any more.
            if (shown && !before && page && typeof page.onCloseDialogs === "function")
                page.onCloseDialogs();
            Waiting.also(!!shown && !(state.live && state.live.paused));
            var next = shown ? JSON.stringify([shown.text, shown.vote, returned()]) : "";
            if (next !== drawn) {
                drawn = next;
                patch.redraw();
            }
        }

        function codeOf() {
            return (state && state.code) || null;
        }

        function decline() {
            declined = { stage: stage, code: codeOf() };
        }

        // Until his game or the host is at another start, or he is in another room. A room that names no session says nothing
        // about it: that is what it says right after a gap.
        function lookDeclined() {
            if (!declined)
                return;
            var code = codeOf();
            var r = state && state.live ? model.read(state, context()) : null;
            if ((model.isSession(stage) && stage !== declined.stage) || (code && declined.code && code !== declined.code) || (r && r.gate))
                declined = null;
        }

        // A part, a driver or the room's word can change in any second, so all of it is asked again before the press.
        function ready() {
            return !declined && !went && !asks() && !!setup && typeof setup.onAdvanceNext === "function" && !(setup.state && setup.state.disableContinueButton) && !(std.menu && std.menu.isOpen) && (!std.gate || std.gate.held !== false)
                && !!data && joins(state, context()) && complete(data, stage) && !(std.gate && std.gate.needs && (std.gate.needs() || []).length);
        }

        function stopJoin() {
            clearTimeout(joinTimer);
            joinTimer = null;
            joinAt = 0;
            Waiting.joining(null);
            setupPatch.redraw();
        }

        function lookJoin() {
            lookDeclined();
            if (context().kept)
                went = true;
            if (!joinAt) {
                clearTimeout(joinTimer);
                joinTimer = null;
                if (!ready()) {
                    // The page is right and only something of the game is missing or open: the room won't tell when that is over.
                    if (!declined && !went && joins(state, context()))
                        joinTimer = setTimeout(lookJoin, 1000);
                    return;
                }
                joinAt = Date.now() + JOIN_S * 1000;
                setupPatch.redraw();
                return tick();
            }
            // Into his set-up, back, a list of the page opened or his own press: from here on the start is his.
            if (screen !== SETUP || context().kept || asks())
                decline();
            if (!ready()) {
                stopJoin();
                lookJoin();
            }
        }

        function tick() {
            clearTimeout(joinTimer);
            joinTimer = null;
            lookJoin();
            if (gone || !joinAt)
                return;
            var left = Math.ceil((joinAt - Date.now()) / 1000);
            if (left > 0) {
                Waiting.joining(left);
                joinTimer = setTimeout(tick, 1000);
                return;
            }
            var page = setup;
            // Once only: a start that doesn't come through is his to press again.
            decline();
            stopJoin();
            // What the game's own start button does.
            page.onAdvanceNext();
        }

        function changeSetup() {
            decline();
            stopJoin();
        }

        function tell() {
            clearTimeout(retry);
            retry = null;
            var live = state && state.live;
            var me = live ? list(live.members).filter(function (m) { return m.id === live.me; })[0] : null;
            var others = me ? live.members.filter(function (m) { return m.connected && m.id !== me.id; }).map(function (m) { return m.id; }).sort() : [];
            // Who comes back, or into the next room, has not heard it.
            if (!others.length)
                word = "";
            if (gone || !me || !me.host || !screen || !act || typeof act.topic !== "function" || !model.isSession(stage))
                return;
            var key = stage + "|" + choice;
            var full = key + "|" + codeOf() + "|" + others.join();
            if (!others.length || full === word)
                return;
            // Somebody who joins hears it again under the same number, so nobody follows one choice twice.
            if (toldOf !== key)
                wordId = String(Date.now());
            toldOf = key;
            word = full;
            var failed = function () {
                if (gone || word !== full)
                    return;
                word = "";
                retry = setTimeout(tell, RETRY_MS);
            };
            act.topic({ topic: FIA, body: { text: wordText(me.name || "The host", stage, choice), weekend: { id: wordId, stage: stage, choice: choice } } })
                .then(function (r) { if (!r || !r.ok) failed(); }, failed);
        }

        function chooses() {
            var race = state && state.live && state.live.race;
            var r = race && race.chooses === true ? model.read(state, context()) : null;
            return !!r && r.isHost && r.others.some(function (m) { return !m.spectator; }) && !model.linkOnly(state, context());
        }

        // The game's own press, without the room's vote in between.
        function simulate(c, how) {
            c[how].stock.call(c, true);
        }

        function ask(c, how, to, alone) {
            if (asking)
                return;
            asking = true;
            Promise.resolve(act.choice({ choice: SIMULATE, to: to, alone: alone })).then(null, function () { return null; }).then(function (r) {
                asking = false;
                // A room that takes no vote leaves the simulation to the host, as before there was one.
                if (!gone && !(r && r.ok) && page === c && screen === NAME)
                    simulate(c, how);
            });
        }

        // Once the host has answered the page's question, the room is asked before the game starts to simulate.
        function takeSimulate(c) {
            SIMULATES.forEach(function (how) {
                var stock = c[how];
                if (typeof stock !== "function" || stock.stock)
                    return;
                c[how] = function (closed) {
                    if (gone || !closed || !chooses())
                        return stock.call(c, closed);
                    ask(c, how, reaches(how, stage, order, c.state && c.state.skipEventTargetStage), false);
                };
                c[how].stock = stock;
            });
        }

        function howFor(c, to) {
            return SIMULATES.filter(function (how) { return reaches(how, stage, order, c.state && c.state.skipEventTargetStage) === to; })[0] || null;
        }

        function lookVote() {
            var before = voting;
            voting = hostVote(state, context());
            var c = page;
            if (voting && voting.go && simulated !== voting.id && c) {
                var how = howFor(c, voting.to);
                if (how && c[how] && c[how].stock) {
                    simulated = voting.id;
                    note("simulating with the room, " + model.stageName(stage));
                    simulate(c, how);
                }
            }
            if (JSON.stringify(before) !== JSON.stringify(voting))
                patch.redraw();
        }

        function big(at, text, buttons) {
            return at.h("div", { key: "f1m-options", className: "f1m-options" }, Kit.h(Kit.Text, { size: "l" }, text), buttons.map(function (b) {
                return at.h("div", { key: b.label, className: "f1m-options-stop" }, Kit.h(Kit.Button, { label: b.label, size: "l", focus: true, onSelect: b.on }));
            }));
        }

        function draw(tree, at) {
            if (voting)
                return change(tree, function () {
                    var c = page;
                    return big(at, voting.text, voting.decided ? [] : [
                        { label: "Simulate without waiting", on: function () { var how = howFor(c, voting ? voting.to : null); if (how) ask(c, how, voting ? voting.to : null, true); } },
                        { label: "Choose again", on: function () { act.choice({ choice: null, to: null, alone: false }); } }
                    ]);
                });
            if (returned())
                return change(tree, function (v) { return Native.rebuild(v, Object.assign({}, v.attributes, { canSimulate: false, canSkipEvent: false }), v.children); });
            return change(tree, function () {
                var v = shown.vote;
                return big(at, shown.text, v ? [{ label: v.label, on: function () { act.choice({ choice: v.vote, to: v.to, alone: false }); } }] : []);
            });
        }

        var patch = native.wrap(PAGE, NAME, {
            when: function (_props, self) {
                page = self;
                takeSimulate(self);
                return !!shown || !!voting;
            },
            render: draw
        });
        var setupPatch = native.wrap(SETUP_PAGE, "PreSessionView", {
            inner: true,
            when: function (_props, self) {
                if (setup !== self) {
                    setup = self;
                    Promise.resolve().then(look);
                }
                return !!joinAt;
            },
            render: function (tree, at) {
                return Native.inside(tree, "PreSessionView_infoPanel", function (v) {
                    return Native.append(v, at.h("div", { key: "f1m-join", className: "f1m-options-stop" }, Kit.h(Kit.Button, { label: "Change set-up", wide: true, focus: true, onSelect: changeSetup })));
                });
            }
        });
        native.watchScreen(function (at) {
            screen = at.name;
            if (screen !== SETUP) {
                setup = null;
                went = false;
            }
            choice = chosen(choice, screen);
            if (screen !== NAME)
                page = null;
            look();
            tell();
        });
        var watched = data ? data.watch(["Weekend"], "currentStage", function (value) {
            stage = typeof value === "number" ? value : null;
            order = data.get(["Weekend"], "weekendStageOrder", null) || order;
            look();
            tell();
        }) : null;
        var pressed = std.gate && std.gate.onStartPressed ? std.gate.onStartPressed(look) : null;
        var unwatch = store.watch(pickState, function (next) {
            state = next;
            look();
            tell();
        }, { now: true });

        return function () {
            if (gone)
                return;
            gone = true;
            if (page)
                SIMULATES.forEach(function (how) { if (page[how] && page[how].stock) page[how] = page[how].stock; });
            unwatch();
            [enterTimer, strandedTimer, retry, joinTimer].forEach(clearTimeout);
            joinAt = 0;
            Waiting.joining(null);
            if (pressed)
                pressed.remove();
            if (watched)
                watched.remove();
            Waiting.also(false);
            native.remove();
            if (releaseKit)
                releaseKit();
        };
    }

    return { id: "options", model: { scene: scene, hostVote: hostVote, reaches: reaches, pickState: pickState, chosen: chosen, wordOf: wordOf, joins: joins, complete: complete, asks: asks }, mount: mount };
});
