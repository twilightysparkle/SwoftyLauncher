// While the host's days run, a guest sees them pass in the game's own calendar strip: every day in order, to the one it
// stopped on. The career they led to comes after it. Nothing is written to the game's data or its career.
define(["./native"], function (Native) {
    "use strict";

    var PANEL = "project/modules/teamManagement/TimeProgressionPanel";
    var DATA = "common/core/DataStore";
    var AUDIO = "common/core/Audio";
    var NAVIGATION = "project/utils/TeamManagementNavigation";
    var SCREENS = "project/data/TeamScreens";
    var DAY = 86400000;
    var TILES = 8;
    // The game's slide takes 0.2 s. Without its end the day changes anyway.
    var SLIDE_MS = 400;
    // Further behind than this, the days change without the slide, all of them within CATCH_UP_MS.
    var SLIDES = 2;
    var CATCH_UP_MS = 900;
    var FASTEST_MS = 40;
    var SLOWEST_MS = 200;
    // A run that says nothing new for so long must not keep the game covered.
    var QUIET_MS = 20000;
    // More days than a season has can't be one run.
    var MOST_DAYS = 366;
    // The game's pages that open without anything chosen, and the ones each stands for.
    var PAGES = [
        ["Calendar", /^Calendar$/],
        ["CircuitList", /^Circuit/],
        ["Cars", /^Cars?(?!eer)/],
        ["Drivers", /^Driver/],
        ["Scouting", /^Scouting/],
        ["Staff", /^Staff/],
        ["Headquarters", /^(?:Headquarters|HQ)/],
        ["Board", /^Board/],
        ["Finances", /^Financ/],
        ["Standings", /^Standings/],
        ["Inbox", /^Inbox$/]
    ];

    // What stopped the days for one player, by the room's word for it.
    var EVENTS = {
        design: "A design is finished",
        research: "Research is finished",
        part: "A part is finished",
        building: "A building is finished",
        refurbishment: "A refurbishment is finished",
        scouting: "A scouting report is in",
        contract_accepted: "A contract offer was accepted",
        contract_counter: "A contract offer got a counter-offer",
        contract_rejected: "A contract offer was rejected",
        contract_expired: "A contract has expired",
        staff_joined: "Someone joined the team",
        staff_left: "Someone left the team",
        driver_rating: "Driver rating changed",
        staff_rating: "Staff rating changed"
    };

    function list(v) {
        return Array.isArray(v) ? v : [];
    }

    // The page to open again for a player who was on `screen`, or null for the home page and one we can't open.
    function pageOf(screen) {
        var hit = PAGES.filter(function (p) { return p[1].test(String(screen || "")); })[0];
        return hit ? hit[0] : null;
    }

    // The game's date, `n` days later: [ms, s, min, h, day, month, year].
    function dateAfter(date, n) {
        if (!date || !(date[4] > 0) || !(date[5] > 0) || !(date[6] > 0))
            return date;
        var d = new Date(Date.UTC(date[6], date[5] - 1, date[4]) + n * DAY);
        return [0, 0, 0, 0, d.getUTCDate(), d.getUTCMonth() + 1, d.getUTCFullYear()];
    }

    // How long a day stays when `behind` more are to come within `left` ms.
    function pace(behind, left) {
        return Math.max(FASTEST_MS, Math.min(SLOWEST_MS, Math.floor(left / Math.max(1, behind))));
    }

    // A run of days we can show. Anything else a room may say of days shows nothing and holds nothing up.
    function known(days) {
        var ahead = days && typeof days === "object" ? days.day - days.from : NaN;
        return !!days && typeof days.run === "number" && typeof days.from === "number" && typeof days.day === "number" && ahead >= 0 && ahead <= MOST_DAYS && Math.floor(ahead) === ahead;
    }

    function select(state) {
        var live = state && state.room && state.live;
        if (!live)
            return null;
        var days = live.days;
        return {
            link: (state.link && state.link.state) || null,
            racing: !!live.race,
            days: known(days) ? days : null,
            names: list(live.members).map(function (m) { return { id: m.id, name: m.name }; }),
            back: typeof live.back === "string" ? live.back : null
        };
    }

    // What the strip's button says. Who the days stopped for comes from the room, by name.
    function words(days, names) {
        if (!days || days.running)
            return ["Days are running", "For everyone in the room"];
        var stopped = days.stopped || {};
        var events = list(stopped.for).map(function (e) {
            var m = names.filter(function (n) { return n.id === (e && e.who); })[0];
            return m && m.name ? { name: m.name, what: Object.prototype.hasOwnProperty.call(EVENTS, e.what) ? EVENTS[e.what] : null } : null;
        }).filter(Boolean);
        if (events.length && stopped.what === "race_weekend")
            return ["The race weekend starts", events.length > 1 ? "And news for " + events.length + " players" : "And news for " + events[0].name];
        if (events.length === 1)
            return ["Stopped for " + events[0].name, events[0].what || "Their team has news"];
        if (events.length)
            return ["The days stopped", "For " + (events.length > 2 ? events.length + " players" : events[0].name + " and " + events[1].name)];
        if (stopped.what === "race_weekend")
            return ["The days stopped", "The race weekend starts"];
        return ["The days stopped", "For everyone in the room"];
    }

    function mount(std, store, act) {
        if (!std.screen || std.screen.view !== "TeamManagement" || !act || typeof act.strip !== "function")
            return function () { };
        var gone = false;
        var native = Native.create(std);
        var game = {};
        var panel = null;
        var screen = "";
        var view = null;
        var names = [];
        var timer = 0;
        var quiet = 0;
        // The run on the strip, with how many of its days were shown and when it should have caught up.
        var play = null;
        // The days a strip that is closing ran for. Until it is gone its button keeps our words and does nothing.
        var closing = null;
        // A load brings a new page, so there is one way back at most.
        var returned = false;
        // The run this page is through with, and how many of its days it showed.
        var through = { run: null, shown: 0 };

        function safely(what, fn) {
            try {
                return fn();
            } catch (e) {
                std.log.warn("the strip: " + what + " failed: " + ((e && e.message) || e));
                return undefined;
            }
        }

        function value(context, name) {
            return game.data.getValue(context, name);
        }

        function say(action) {
            if (game.audio)
                safely("a sound", function () { game.audio.onAction(panel, action); });
        }

        function wait(ms, fn) {
            clearTimeout(timer);
            timer = setTimeout(function () {
                timer = 0;
                if (!gone && play)
                    safely("a day", fn);
            }, ms);
        }

        function tiles() {
            var out = [];
            for (var i = 0; i < TILES; i++) {
                var n = play.shown + i;
                var date = dateAfter(play.date, n);
                out.push({ day: play.base + n, dayInMonth: date ? date[4] : 0, dayOfWeek: (play.first + n) % 7, index: play.index + n });
            }
            return out;
        }

        function target() {
            return Math.max(play.shown, play.days.day - play.days.from);
        }

        function show(sliding) {
            play.sliding = sliding;
            panel._days = tiles();
            panel.setState({ currentDay: play.base + play.shown, currentDate: dateAfter(play.date, play.shown), animateDayChange: sliding });
        }

        function slid() {
            if (!play || !play.sliding)
                return;
            clearTimeout(timer);
            timer = 0;
            play.shown += 1;
            show(false);
            next();
        }

        function next() {
            var behind = target() - play.shown;
            if (behind <= 0) {
                if (!play.days.running)
                    end();
                return;
            }
            say("tick");
            if (behind <= SLIDES) {
                show(true);
                wait(SLIDE_MS, slid);
                return;
            }
            play.shown += 1;
            show(false);
            wait(pace(behind, play.until - Date.now()), next);
        }

        function own() {
            panel.updateCurrentDay = function () { };
            panel.getAllDays = function () { };
            panel.onDayChange = function () { };
            panel.onStopAdvancing = function () { };
            panel.onDayChangeAnimateComplete = function () { safely("a slide", slid); };
        }

        function begin(days) {
            var base = value(["Calendar"], "currentDay");
            var date = value(["Calendar"], "currentDate");
            var day0 = value(["Calendar", "UpcomingDays", "0"], "day");
            if (typeof base !== "number" || !date || typeof day0 !== "number" || panel.state.advancing || panel.state.animateHide)
                return;
            var kept = {};
            ["updateCurrentDay", "getAllDays", "onDayChange", "onStopAdvancing", "onDayChangeAnimateComplete"].forEach(function (k) {
                kept[k] = Object.prototype.hasOwnProperty.call(panel, k) ? { is: panel[k] } : null;
            });
            play = {
                run: days.run, days: days, base: base, date: date, index: base - day0, kept: kept,
                first: Number(value(["Calendar", "UpcomingDays", String(base - day0)], "dayOfWeek")) || 0,
                shown: through.run === days.run ? through.shown : 0, sliding: false, until: Date.now() + CATCH_UP_MS
            };
            own();
            panel.onAdvancingChange(true);
            play.date0 = panel._dateListenerID;
            play.own = game.data.getPropertyListener(["MainHud"], "advancing", function (on) {
                if (on && play)
                    safely("the game's own days", giveWay);
            });
            show(false);
            tell({ run: days.run, screen: screen || undefined });
            heard();
            next();
        }

        function tell(body) {
            safely("the room", function () { act.strip(body); });
        }

        // The run is over on this page and the panel has the game's own functions again.
        function release() {
            clearTimeout(timer);
            clearTimeout(quiet);
            timer = quiet = 0;
            through = { run: play.run, shown: play.shown };
            var was = play;
            play = null;
            safely("the panel", function () {
                Object.keys(was.kept).forEach(function (k) {
                    if (was.kept[k])
                        panel[k] = was.kept[k].is;
                    else
                        delete panel[k];
                });
                game.data.releaseListener(was.own);
            });
            return was;
        }

        // This game runs days itself, and the strip now shows those. The panel hears of them before us or after us. A listener
        // it made before has our function for a new day, so it gets one with its own.
        function giveWay() {
            var was = release();
            var opened = panel._dateListenerID !== was.date0;
            closing = null;
            game.data.releaseListener(was.date0);
            if (opened)
                game.data.releaseListener(panel._dateListenerID);
            panel._dateListenerID = opened ? game.data.getPropertyListener(["Calendar"], "currentDay", panel.onDayChange) : 0;
            panel.setState({ animateDayChange: false });
            panel.updateCurrentDay();
            panel.getAllDays();
            panel.forceUpdate();
            tell({});
        }

        // The strip goes as the game's own does.
        function end() {
            if (!play)
                return;
            closing = release().days;
            safely("the strip's end", function () {
                // The game's own mark for a Stop that was pressed: it asks its game for nothing until its next run.
                panel._stopPressed = true;
                panel.setState({ animateDayChange: false });
                panel.onAdvancingChange(false);
            });
            tell({});
        }

        function heard() {
            clearTimeout(quiet);
            quiet = setTimeout(function () {
                quiet = 0;
                if (!gone)
                    end();
            }, QUIET_MS);
        }

        // A run the page is through with starts again only for days it hasn't shown.
        function wanted(days) {
            if (!days || view.racing || view.link === "closed")
                return false;
            var ahead = days.day - days.from;
            return through.run === days.run ? ahead > through.shown : days.running || ahead > 0;
        }

        function follow() {
            if (view)
                names = view.names;
            if (gone || !panel || !game.data)
                return;
            if (play && (!view || view.racing || view.link === "closed"))
                return end();
            var days = view && view.days;
            if (play) {
                if (days && days.run === play.run) {
                    if (days.day !== play.days.day || days.running !== play.days.running) {
                        play.until = Date.now() + CATCH_UP_MS;
                        heard();
                    }
                    play.days = days;
                } else {
                    // The career is in already, or another run began: the days known so far are the last ones.
                    play.days = Object.assign({}, play.days, { running: false });
                }
                panel.forceUpdate();
                if (!timer && !play.sliding)
                    next();
                return;
            }
            if (wanted(days))
                begin(days);
        }

        // After a load the game is on its home page: a player who hasn't gone anywhere yet comes back to where they were.
        function goBack() {
            if (gone || returned || !view || !view.back || !game.navigation || !game.ids || !screen)
                return;
            returned = true;
            var page = pageOf(view.back);
            if (page && screen === "Dashboard" && typeof game.ids[page] === "number" && !native.dialogOpen())
                game.navigation.set(game.ids[page]);
            tell({});
        }

        function changed(next) {
            view = next;
            safely("the days", follow);
            safely("the way back", goBack);
        }

        var unwatch = store.watch(select, function (next) {
            if (!gone)
                changed(next);
        });

        native.watchScreen(function (at) {
            screen = at.name;
            safely("the way back", goBack);
        });

        if (std.game && typeof std.game.require === "function")
            Promise.all([DATA, AUDIO, NAVIGATION, SCREENS].map(function (id) {
                return std.game.require(id).then(null, function () { return null; });
            })).then(function (m) {
                if (gone || !m[0])
                    return;
                game.data = m[0];
                game.audio = m[1];
                game.navigation = m[2];
                game.ids = m[3] && m[3].ScreenID;
                native.wrap(PANEL, "TimeProgressionPanel", {
                    when: function (_props, self) {
                        if (!play)
                            panel = self;
                        if (!play && !self.state.advancing && !self.state.animateHide)
                            closing = null;
                        return !!(play || closing) && self === panel;
                    },
                    render: function (tree) {
                        var said = words(play ? play.days : closing, names);
                        return button(tree, { label: said[0], subLabel: said[1], disabled: true });
                    }
                }).ready.then(function () { changed(select(store.get())); });
            });

        return function () {
            if (gone)
                return;
            end();
            gone = true;
            clearTimeout(timer);
            clearTimeout(quiet);
            if (typeof unwatch === "function")
                unwatch();
            native.remove();
            panel = null;
        };
    }

    // The strip with its Stop button's words changed.
    function button(vnode, change) {
        if (!vnode || typeof vnode !== "object")
            return vnode;
        var a = vnode.attributes;
        if (typeof vnode.nodeName === "function" && a && a.advanceType !== undefined && a.manualFocusKey !== undefined)
            return Native.rebuild(vnode, Object.assign({}, a, change), vnode.children);
        var kids = list(vnode.children);
        for (var i = 0; i < kids.length; i++) {
            var next = button(kids[i], change);
            if (next !== kids[i])
                return Native.rebuild(vnode, a, kids.slice(0, i).concat([next], kids.slice(i + 1)));
        }
        return vnode;
    }

    return { id: "strip", model: { select: select, pageOf: pageOf, dateAfter: dateAfter, pace: pace, words: words }, mount: mount };
});
