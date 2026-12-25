// The players are on the same page after a session. A guest's page takes the host's tab each time the host changes it, and
// between two of the host's steps its player looks around freely. The press that ends a page is kept from the game until
// the room leaves that page together; a film ends with the host's skip alone. What ends a wait: the host left the page, the
// host or the room is gone, or the time is over. The kept press then goes to the game, so no button is dead.
define(["./finish", "./kit", "./native", "./waiting", "./words"], function (Finish, Kit, Native, Waiting, Words) {
    "use strict";

    // How long a guest's press waits for a host that isn't on that page, and for a launcher that says nothing.
    var ALONE_MS = 45000;
    var SILENT_MS = 6000;
    var FILM_VIEW = "project/modules/raceWeekend/RaceHighlightsCinematicsView";
    var FILM_BUTTON = "RaceHighlightsCinematicsView_button";
    var TABS_VIEW = "project/modules/raceWeekend/PostRaceSummaryView";
    // Each page the room shares: the event it leaves with, the switch it belongs to, and for a film whether the end of the
    // host's own ends a guest's too.
    var PAGES = {
        RaceOutroCinematics: { event: "SkipCinematics", part: "results", film: true, ends: true },
        RaceReactionsCinematics: { event: "SkipCinematics", part: "results", film: true, ends: true },
        RaceHighlightsCinematics: { event: "SkipCinematics", part: "results", film: true, ends: true },
        PostPracticeSummary: { event: "AdvanceToNextStage", part: "results" },
        DriverPracticeGoals: { event: "AdvanceToNextStage", part: "results" },
        PostQualifyingSummary: { event: "AdvanceToNextStage", part: "results" },
        PostSprintSummary: { event: "PostRaceSummaryClosed", part: "results" },
        PostRaceSummary: { event: "PostRaceSummaryClosed", part: "results", tabs: true },
        PostRaceSummaryPitStops: { event: "PostRacePitStopSummaryClosed", part: "results" }
    };

    function list(v) {
        return Array.isArray(v) ? v : [];
    }

    function rowOf(screen) {
        return Object.prototype.hasOwnProperty.call(PAGES, screen) ? PAGES[screen] : null;
    }

    // The room as this page needs it, or null when nothing is shared: no room, an older one, or its host is gone.
    function pick(state) {
        var live = state && state.room ? state.live : null;
        var race = live && live.race;
        var t = race && race.together;
        if (!t || live.host_left)
            return null;
        var members = list(live.members);
        var host = members.filter(function (m) { return m.host; })[0];
        return { me: live.me, host: !!host && host.id === live.me, hostName: (host && host.name) || "the host", stage: typeof race.stage === "number" ? race.stage : null,
            results: t.results === true, scene: t.scene === true, at: t.screen ? { stage: t.stage, screen: t.screen } : null, tab: typeof t.tab === "number" ? t.tab : null,
            asked: list(t.asked), ready: list(t.ready), mayGo: t.may_go === true, left: list(t.left) };
    }

    function same(a, b) {
        return !!a && !!b && a.stage === b.stage && a.screen === b.screen;
    }

    function shares(room, page) {
        var row = page && rowOf(page.screen);
        return !!room && !!row && room[row.part] === true;
    }

    function leftOf(room, page) {
        return room.left.filter(function (l) { return same(l, page); })[0] || null;
    }

    // Whether a press on `page` is kept from the game now.
    function keeps(room, page) {
        if (!shares(room, page) || leftOf(room, page))
            return false;
        if (room.host)
            return !rowOf(page.screen).film && same(room.at, page) && room.asked.some(function (id) { return id !== room.me; });
        if (same(room.at, page))
            return true;
        // The host is on another page after the session, and never was on this one.
        if (room.at && !(rowOf(room.at.screen) || {}).film)
            return false;
        return room.at !== null || room.stage === null || room.stage === page.stage;
    }

    // Whether a guest's page goes without its player's press. `late`: the host had left it before it opened, so its player
    // hasn't seen it yet.
    function goes(room, page, late) {
        var row = rowOf(page.screen);
        var left = shares(room, page) && !room.host ? leftOf(room, page) : null;
        if (!left)
            return false;
        return row.film ? left.how === "pressed" || row.ends === true : !late;
    }

    function mount(std, store, act) {
        if (!std.screen || std.screen.view !== "RaceWeekend" || !std.gate || typeof std.gate.page !== "function" || !act || typeof act.together !== "function")
            return function () { };
        var gone = false;
        var native = Native.create(std);
        var data = std.game && std.game.data;
        var handles = {};
        var undo = [];
        var room = null;
        var screen = "";
        var stage = data ? data.get(["Weekend"], "currentStage", null) : null;
        // This visit of a page: { stage, screen, late, pressed, since, sent }.
        var page = null;
        var tabs = null;
        var followed = null;
        var told = "";
        var timer = null;
        var silentTimer = null;
        var film = null;
        var said = "";

        // The game's page with the tabs, while it is on screen.
        function tabbed() {
            return tabs && tabs._disable !== true && page && rowOf(page.screen).tabs ? tabs : null;
        }

        function kept() {
            var h = page && handles[rowOf(page.screen).event];
            return !!h && h.kept;
        }

        // The championship this page of the host shows, or null before the game has it.
        function tables() {
            var t = { drivers: Finish.model.championship(std, 1), teams: Finish.model.championship(std, 2) };
            return t.drivers.length && t.teams.length ? t : null;
        }

        function tell(alone) {
            if (!room) {
                told = "";
                return;
            }
            var on = shares(room, page) ? page : null;
            var row = on && rowOf(on.screen);
            var body = on ? { stage: on.stage, screen: on.screen, tab: room.host && tabbed() ? tabs.state.viewIndex : null, film: !!row.film, pressed: on.pressed } : {};
            var championship = on && room.host && tabbed() ? tables() : null;
            if (championship)
                body.tables = championship;
            var key = JSON.stringify(body);
            if (alone)
                body.alone = true;
            else if (key === told || (!on && !told))
                return;
            told = key;
            var asked = page;
            Promise.resolve(act.together(body)).then(function (r) { return !!r && r.ok !== false; }, function () { return false; }).then(function (ok) {
                // A room that doesn't take it leaves the page to the player.
                if (gone || ok || asked !== page)
                    return;
                told = "";
                if (page && kept())
                    send();
            });
        }

        function send() {
            var h = handles[rowOf(page.screen).event];
            page.sent = true;
            if (h)
                h.send();
        }

        // What the player's own press does. true keeps it from the game.
        function press() {
            if (gone || !page || !room || page.sent)
                return false;
            var again = page.pressed && kept();
            page.pressed = true;
            var keep = keeps(room, page);
            if (keep && page.since === null)
                page.since = Date.now();
            Promise.resolve().then(function () {
                if (gone)
                    return;
                tell(keep && again && room && room.host && room.mayGo);
                look();
            });
            return keep;
        }

        function follow() {
            if (!tabbed() || !room || room.host || !same(room.at, page) || room.tab === null || room.tab === followed)
                return;
            followed = room.tab;
            if (tabs.state.viewIndex !== room.tab)
                tabs.onTabChange(room.tab);
        }

        function words() {
            var on = shares(room, page) && !page.sent ? page : null;
            var next = on ? { stage: on.stage, screen: on.screen, kept: kept() } : null;
            var text = JSON.stringify([next, on && room.hostName]);
            if (text === said)
                return;
            said = text;
            Waiting.leaving(next && !rowOf(next.screen).film ? next : null);
            if (film)
                film.redraw();
        }

        // Everything that can end a wait comes through here.
        function look() {
            clearTimeout(timer);
            timer = null;
            if (gone)
                return;
            if (page && !page.sent && room && goes(room, page, page.late))
                send();
            else if (kept()) {
                var left = same(room && room.at, page) ? null : page.since + ALONE_MS - Date.now();
                if (!keeps(room, page) || (left !== null && left <= 0))
                    send();
                else if (left !== null)
                    timer = setTimeout(look, left);
            }
            follow();
            tell(false);
            words();
        }

        function visit() {
            var next = rowOf(screen) && typeof stage === "number" ? { stage: stage, screen: screen } : null;
            if (page ? same(page, next) : !next)
                return;
            // The game moved its stage on under the same page: a kept press still belongs to it.
            if (page && next && page.screen === next.screen) {
                page.stage = next.stage;
                look();
                return;
            }
            // The kept press was for the page that is gone.
            if (page)
                handles[rowOf(page.screen).event].drop();
            page = next ? Object.assign(next, { late: !!room && !!leftOf(room, next), pressed: false, since: null, sent: false }) : null;
            followed = null;
            look();
        }

        function take(state) {
            // With the link down the room's last word stands, so the host seems to be on this page still.
            var link = (state && state.link && state.link.state) || "live";
            var silent = !!state && link !== "closed" && (link !== "live" || /isn't answering/.test(String(state.error || "")));
            if (!silent) {
                clearTimeout(silentTimer);
                silentTimer = null;
                room = link === "closed" ? null : pick(state);
            } else if (silentTimer === null)
                silentTimer = setTimeout(function () { room = null; look(); }, SILENT_MS);
            look();
        }

        Object.keys(PAGES).forEach(function (name) {
            var event = PAGES[name].event;
            if (!handles[event])
                handles[event] = std.gate.page(event, press);
        });
        native.watchScreen(function (at) {
            screen = at.name;
            visit();
        });
        if (data) {
            var watched = data.watch(["Weekend"], "currentStage", function (value) {
                stage = typeof value === "number" ? value : null;
                visit();
            });
            undo.push(function () { watched.remove(); });
        }
        native.wrap(TABS_VIEW, "PostRaceSummaryView", {
            inner: true,
            render: function (tree, c) {
                tabs = c.self;
                Promise.resolve().then(function () {
                    if (gone)
                        return;
                    follow();
                    tell(false);
                });
                return tree;
            }
        });
        film = native.wrap(FILM_VIEW, "RaceHighlightsCinematicsView", {
            inner: true,
            when: function () { return kept() && !!rowOf(page.screen).film; },
            render: function (tree) {
                return Native.inside(tree, FILM_BUTTON, function (button) {
                    var label = Words.fit(Words.TITLE_ROW, ["Waiting for " + room.hostName, "Waiting for the host"]);
                    return Native.rebuild(button, Object.assign({}, button.attributes, { label: Kit.model.gameText(label) }), button.children);
                });
            }
        });
        undo.push(store.watch(function (s) { return { room: !!(s && s.room), error: s && s.error, link: s && s.link && { state: s.link.state }, live: s && s.live && { me: s.live.me, host_left: s.live.host_left,
            members: list(s.live.members).map(function (m) { return { id: m.id, name: m.name, host: !!m.host }; }),
            race: s.live.race ? { stage: s.live.race.stage, together: s.live.race.together || null } : null } }; }, take));
        take(store.get());

        return function () {
            if (gone)
                return;
            gone = true;
            clearTimeout(timer);
            clearTimeout(silentTimer);
            Waiting.leaving(null);
            Object.keys(handles).forEach(function (event) { handles[event].remove(); });
            undo.splice(0).forEach(function (f) { f(); });
            native.remove();
        };
    }

    return { id: "together", model: { PAGES: PAGES, pick: pick, keeps: keeps, goes: goes }, mount: mount };
});
