define(["./kit", "./motion", "./native"], function (Kit, Motion, Native) {
    "use strict";

    var ROW = "project/modules/raceWeekend/raceStandings/RaceStandingsRow";
    var AREA = "weekend.bottom";
    var OTHER_VIEW = ".DataViewContent_root, .StrategyView_root";
    var CONTROLS = ".ControlPanel_container";
    var AWAY = /(^|\s)(hideUI|collapsedUI|dilemma|hidden)(\s|$)/;

    var SHOW_MS = 2800;
    var GAP_MS = 1500;
    var SETTLE_MS = 1000;
    var LATEST_SETTLES = 4;
    var STALE_MS = 6000;
    var FASTEST_AGAIN_MS = 20000;
    var FAST_RATE = 8;
    var CAMERA_MS = 2600;
    var PEOPLE_MS = 8000;
    var RANK = { places: 1, pit: 2, fastest: 3, out: 4 };
    var OVER = ["chequered", "finishing", "finished"];

    function list(v) {
        return Array.isArray(v) ? v : [];
    }

    function liveOf(state) {
        return (state && state.room && state.live) || null;
    }

    function hasTeam(m) {
        return typeof m.team === "number" && m.team > 0 && !m.spectator;
    }

    function owners(state) {
        var live = liveOf(state);
        var out = {};
        list(live && live.members).forEach(function (m) {
            if (hasTeam(m))
                out[m.team] = { id: m.id, name: m.name || "Player", me: m.id === live.me, away: m.connected === false };
        });
        return out;
    }

    function names(all) {
        if (all.length > 3)
            return all.slice(0, 2).join(", ") + " and " + (all.length - 2) + " more";
        return all.length < 2 ? all.join("") : all.slice(0, -1).join(", ") + " and " + all[all.length - 1];
    }

    function speed(rate) {
        return typeof rate === "number" && rate > 0 ? Math.round(rate * 10) / 10 + "x" : null;
    }

    function isRace(kind) {
        return kind === "race" || kind === "sprint";
    }

    function sees(live, me, noun, short) {
        var showing = live.race.showing;
        if (me && me.host)
            return { on: true, text: "Your game runs it", tone: null };
        if (showing && showing.shows === true && live.race.frames_stale === true)
            return { on: true, text: "Waiting for the host's game", tone: "waiting" };
        if (live.not_live || (showing && showing.shows === false))
            return { on: false, text: "Your game doesn't show the host's " + noun + " right now", tone: "warning" };
        if (showing && showing.shows === true)
            return { on: true, text: short ? "Live" : "You see the host's " + noun + " live", tone: "live" };
        return { on: true, text: "The host's game runs it", tone: null };
    }

    function status(state, kind) {
        var live = liveOf(state);
        if (!live || !live.race || live.race.gate || live.host_left)
            return null;
        var members = list(live.members);
        var find = function (test) { return members.filter(test)[0] || null; };
        var me = find(function (m) { return m.id === live.me; });
        var noun = isRace(kind) ? "race" : "session";
        var call = function (m) { return m.id === live.me ? "You" : m.name || "Player"; };
        var own = function (m) { return m.id === live.me; };
        var here = members.filter(function (m) { return m.connected !== false; });
        here = here.filter(own).concat(here.filter(function (m) { return !own(m); }));
        var racing = here.filter(hasTeam);
        var watching = here.filter(function (m) { return m.spectator; });
        var away = members.filter(function (m) { return m.connected === false && hasTeam(m); });
        var people = [];
        if (racing.length)
            people.push(names(racing.map(call)) + (racing.length === 1 && !own(racing[0]) ? " races" : " race"));
        if (watching.length)
            people.push(names(watching.map(call)) + (watching.length === 1 && !own(watching[0]) ? " watches" : " watch"));
        if (away.length)
            people.push(names(away.map(call)) + (away.length === 1 && !own(away[0]) ? " is away" : " are away"));
        var by = live.race.rate_by && live.race.rate_by.member;
        var setter = by ? find(function (m) { return m.id === by; }) : null;
        return {
            title: "Shared " + noun,
            rate: speed(live.race.rate),
            by: setter ? "set by " + (own(setter) ? "you" : setter.name) : null,
            sees: sees(live, me, noun, !!setter && !!setter.host),
            people: people.join(". ")
        };
    }

    function lapTime(s) {
        if (typeof s !== "number" || !(s > 0))
            return "";
        var ms = Math.round(s * 1000);
        var rest = ms % 60000;
        var text = Math.floor(rest / 1000) + "." + ("00" + rest % 1000).slice(-3);
        return ms < 60000 ? text : Math.floor(ms / 60000) + ":" + (rest < 10000 ? "0" : "") + text;
    }

    function momentText(m) {
        var n = Math.abs(m.delta || 0);
        switch (m.kind) {
            case "places": return m.code + (m.delta > 0 ? " gains " : " loses ") + (n === 1 ? "a place" : n + " places") + ", now P" + m.position;
            case "pit": return m.code + " pits" + (m.position ? " from P" + m.position : "");
            case "fastest": return m.code + " sets the fastest lap" + (m.time ? ", " + lapTime(m.time) : "");
            default: return m.code + " is out";
        }
    }

    // Turns the cars of players into at most one moment at a time. All waits are real seconds, so it reads the same at 16x.
    function createMoments() {
        var known = {};
        var queue = [];
        var current = null;
        var quiet = 0;
        var key = null;
        var clock = null;
        var fastest;
        var fastestAt = {};

        function reset() {
            known = {};
            queue = [];
            current = null;
            quiet = 0;
            fastest = undefined;
            fastestAt = {};
        }

        function add(now, car, kind, more) {
            var m = Object.assign({ kind: kind, carId: car.carId, teamId: car.teamId, code: (car.driver && car.driver.code) || "Car", at: now, position: car.position }, more);
            queue = queue.filter(function (q) {
                if (q.carId !== m.carId)
                    return true;
                if (q.kind === kind && kind === "places")
                    m.delta += q.delta;
                return q.kind !== kind && kind !== "out";
            });
            if (kind !== "places" || m.delta)
                queue.push(m);
        }

        function track(now, car, racing, calm, settle) {
            var k = known[car.carId];
            var out = car.status === "dnf";
            var pit = !!(car.inPit || car.inGarage);
            if (!k) {
                known[car.carId] = { from: car.position, at: car.position, since: now, moved: now, pit: pit, out: out };
                return;
            }
            if (out && !k.out)
                add(now, car, "out");
            k.out = out;
            if (out || car.finished || !racing)
                return;
            if (car.inPit && !k.pit && !calm && car.lap > 0)
                add(now, car, "pit", { position: k.from || car.position });
            if (pit || calm || k.pit)
                k.from = null;
            k.pit = pit;
            if (car.position !== k.at) {
                if (k.at === k.from)
                    k.moved = now;
                k.at = car.position;
                k.since = now;
            }
            if (pit || calm || car.position === null || !(car.lap > 1))
                return;
            if (now - k.since < settle && (k.from === null || now - k.moved < settle * LATEST_SETTLES))
                return;
            if (k.from !== null && k.at !== k.from)
                add(now, car, "places", { delta: k.from - k.at });
            k.from = k.at;
        }

        function step(now, input) {
            var s = input.session;
            var time = typeof s.raceTime === "number" ? s.raceTime : null;
            if (key !== s.stageName || (time !== null && clock !== null && time < clock - 1))
                reset();
            key = s.stageName;
            clock = time;
            if (!s.inSession || OVER.indexOf(s.state) >= 0) {
                queue = [];
                current = null;
                return null;
            }
            var racing = isRace(s.kind);
            var calm = !!(s.safetyCar || s.vsc || s.redFlag);
            var fast = input.rate >= FAST_RATE;
            list(input.cars).forEach(function (car) {
                if (!input.owners[car.teamId])
                    return;
                track(now, car, racing, calm, fast ? SETTLE_MS * 1.8 : SETTLE_MS);
                var f = s.fastestLap;
                if (!f || fastest === undefined || f.driverId !== car.driverId || calm || (racing && !(car.lap > 2)))
                    return;
                if ((fastest && fastest.driverId === f.driverId && fastest.time === f.time) || now - (fastestAt[car.carId] || -FASTEST_AGAIN_MS) < FASTEST_AGAIN_MS)
                    return;
                fastestAt[car.carId] = now;
                add(now, car, "fastest", { time: f.time });
            });
            fastest = s.fastestLap || null;
            queue = queue.filter(function (m) { return now - m.at < STALE_MS && (!calm || m.kind === "out"); });
            if (current && now < current.until && (!calm || current.kind === "out"))
                return current;
            current = null;
            var ready = queue.filter(function (m) { return m.kind !== "places" || known[m.carId].at === m.position; });
            if (now < quiet || !ready.length)
                return null;
            var next = ready.reduce(function (a, b) { return RANK[b.kind] > RANK[a.kind] ? b : a; });
            queue = queue.filter(function (m) { return m !== next; });
            var owner = input.owners[next.teamId];
            current = Object.assign({}, next, { until: now + SHOW_MS, name: owner.me ? "You" : owner.name, text: momentText(next) });
            quiet = current.until + (fast ? GAP_MS * 2 : GAP_MS);
            return current;
        }

        return { step: step, reset: reset };
    }

    // Who runs a car, told in the line: the tower has no free room for a name.
    function whoRuns(owner, teamId, code) {
        return owner && !owner.me ? { teamId: teamId, name: owner.name, text: "manages " + (code || "this car") } : null;
    }

    function mapCss(teams) {
        return teams.map(function (t) {
            return ".MinimapDot_dot.small.team" + t + " { border-width: 0.1666666667rem; }";
        }).join("\n");
    }

    function mountMap(std, store) {
        var sheet = null;
        function paint(teams) {
            if (sheet)
                sheet.remove();
            sheet = teams ? std.game.cssText(mapCss(teams.split(","))) : null;
        }
        var off = store.watch(function (state) { return Object.keys(owners(state)).join(","); }, paint, { now: true });
        return function () {
            off();
            paint("");
        };
    }

    function buildLine(std) {
        var h = Kit.h;

        return class LiveLine extends std.preact.Component {
            componentDidMount() {
                this.moved();
            }

            componentDidUpdate() {
                this.moved();
            }

            componentWillUnmount() {
                if (this.root)
                    Motion.stop(this.root);
                this.root = null;
            }

            moved() {
                var view = this.props.view;
                var what = !view.shown ? null : view.moment || (view.who ? view.who.name + view.who.text : "status");
                var rate = view.status && view.status.rate;
                if (what !== this.what && what && this.root)
                    Motion.enter(this.root, view.moment ? "rise" : "fade", { sound: false });
                else if (what === "status" && this.rate && rate && rate !== this.rate && this.rateEl)
                    Motion.enter(this.rateEl, "pulse", { sound: false });
                this.what = what;
                this.rate = rate;
            }

            render() {
                var self = this;
                var view = self.props.view;
                var s = view.status;
                var m = view.moment || view.who;
                var people = view.people && s && s.sees.on && s.people;
                if (!view.shown || !s)
                    return null;
                return h("div", { className: Kit.cls("mp-live-line", view.raised && "mp-live-line-raised") },
                    h("div", { className: "ControlPanel_content_glassBorder" }),
                    h("div", { className: "ControlPanel_content_glassBorderInner" }),
                    h("div", { className: "mp-live-body" },
                        h("div", { className: "mp-live-row", ref: function (el) { self.root = el; } },
                            m ? [h("div", { key: "mark", className: "mp-live-mark", style: { backgroundColor: Kit.teamVar(m.teamId) } }),
                                h("div", { key: "player", className: "mp-live-player" }, m.name),
                                h("div", { key: "text", className: "mp-live-text" }, m.text)]
                                : [h("div", { key: "title", className: "mp-live-title" }, s.title),
                                    people ? h("div", { key: "people", className: "mp-live-people" }, s.people) : null,
                                    !people && s.rate ? h("div", { key: "rate", className: "mp-live-rate", ref: function (el) { self.rateEl = el; } }, s.rate) : null,
                                    !people && s.by ? h("div", { key: "by", className: "mp-live-by" }, s.by) : null,
                                    !people ? h("div", { key: "sees", className: Kit.cls("mp-live-sees", s.sees.tone && "mp-tone-" + s.sees.tone) }, s.sees.text) : null])));
            }
        };
    }

    function mountHud(std, store) {
        var h = std.h;
        var release = Kit.use(std);
        var moments = createMoments();
        var native = Native.create(std);
        var rows = null;
        var teams = {};
        var stage = null;
        var hovered = null;
        var camera = null;
        var cameraUntil = 0;
        var peopleUntil = 0;
        var view = { shown: false, raised: false, people: false, moment: null, who: null, status: null };
        var line = std.ui.mount(AREA, buildLine(std), { view: view }, { live: false });

        function marks(row) {
            var owner = teams[row.state.teamID];
            var id = row.props.standing.carID;
            if (row.state.hover)
                hovered = row;
            if (!owner || owner.me)
                return [];
            var now = !!view.moment && view.moment.carId === id;
            return [h("div", { key: "mp-live-edge", className: Kit.cls("mp-live-edge", now && "mp-live-edge-now"), style: { backgroundColor: Kit.teamVar(row.state.teamID) } })];
        }

        function follow(row) {
            if (row.props.selectedDriverID !== row.props.standing.driverID || camera === row.props.standing.carID)
                return;
            cameraUntil = camera === null ? 0 : Date.now() + CAMERA_MS;
            camera = row.props.standing.carID;
        }

        function asked(now) {
            if (hovered && (!hovered.state.hover || hovered._disable))
                hovered = null;
            var id = hovered ? hovered.props.standing.carID : now < cameraUntil ? camera : null;
            var car = id === null ? null : list(std.race.cars).filter(function (c) { return c.carId === id; })[0];
            var next = car ? whoRuns(teams[car.teamId], car.teamId, car.driver && car.driver.code) : null;
            return next && view.who && next.name === view.who.name && next.text === view.who.text ? view.who : next;
        }

        function draw(next) {
            var changed = Object.keys(next).some(function (k) { return next[k] !== view[k]; });
            if (!changed)
                return;
            var before = view;
            view = Object.assign({}, view, next);
            line.update({ view: view });
            if (rows && before.moment !== view.moment)
                rows.redraw();
        }

        function onScreen() {
            var controls = document.querySelector(CONTROLS);
            return !!controls && !AWAY.test(String(controls.className || "")) && !document.querySelector(OTHER_VIEW);
        }

        function restate(kind) {
            var next = status(store.get(), kind);
            if (next && view.status && next.people !== view.status.people)
                peopleUntil = Date.now() + PEOPLE_MS;
            draw({ status: next });
        }

        function poll() {
            if (!std.screen.is("weekend"))
                return draw({ shown: false, moment: null, who: null });
            var now = Date.now();
            var s = std.race.session;
            if (s.stageName !== stage) {
                stage = s.stageName;
                restate(s.kind);
                if (s.inSession)
                    peopleUntil = now + PEOPLE_MS;
            }
            var shared = !!view.status && view.status.sees.on;
            var moment = null;
            if (shared)
                moment = moments.step(now, { session: s, cars: std.race.cars, owners: teams, rate: store.get().live.race.rate });
            else
                moments.reset();
            draw({ shown: !!view.status && s.inSession && onScreen(), raised: !!s.paused, people: now < peopleUntil, moment: moment, who: asked(now) });
        }

        var offTeams = store.watch(owners, function (next) {
            teams = next || {};
            if (rows)
                rows.redraw();
        }, { now: true });
        var offStatus = store.watch("live", function () { restate(std.race.session.kind); }, { now: true });
        var sub = std.events.on("poll", poll);

        rows = native.wrap(ROW, "RaceStandingsRow", {
            render: function (tree, at) { follow(at.self); return marks(at.self).reduce(Native.append, tree); }
        });

        return function () {
            sub.remove();
            offTeams();
            offStatus();
            native.remove();
            rows = null;
            line.remove();
            release();
        };
    }

    return {
        id: "live",
        model: {
            owners: owners, names: names, speed: speed, status: status, lapTime: lapTime, momentText: momentText,
            createMoments: createMoments, whoRuns: whoRuns, mapCss: mapCss
        },
        mount: function (std, store) {
            var where = std.screen.view;
            if (where === "MinimapContent")
                return mountMap(std, store);
            return where === "RaceWeekend" ? mountHud(std, store) : function () { };
        }
    };
});
