// Race control for a room: messages in the game's own race control banner, and the host's race control panel.
// The game's message queue belongs to its engine and is never written to. A message of ours waits until the game's own
// place is empty, and leaves at once when the game has something to say.
define(["./kit", "./motion", "./place"], function (Kit, Motion, Place) {
    "use strict";

    var RW = "project/modules/raceWeekend/";

    // Lower goes first. `ms` is the time on screen (the game's own: 5000, long ones 6500), `ttl` how long it may wait.
    var KINDS = {
        decision: { rank: 0, ms: 6500, ttl: 120000 },
        fia: { rank: 1, ms: 6500, ttl: 120000 },
        pause: { rank: 2, ms: 5000, ttl: 15000 },
        stands: { rank: 2, ms: 5000, ttl: 15000 },
        lost: { rank: 3, ms: 5000, ttl: 30000 },
        report: { rank: 4, ms: 5000, ttl: 60000 },
        ask: { rank: 4, ms: 5000, ttl: 20000 },
        ending: { rank: 5, ms: 5000, ttl: 20000 },
        rate: { rank: 6, ms: 3500, ttl: 6000 },
        back: { rank: 7, ms: 4000, ttl: 20000 },
        joined: { rank: 7, ms: 4000, ttl: 20000 },
        left: { rank: 7, ms: 4000, ttl: 20000 }
    };
    var OFFICIAL_RANK = 1;
    // Who paused, and whose game stands still, stays on the line at the top for as long as it is so.
    var elsewhere = ["pause", "stands"];
    var QUEUE_MAX = 12;
    var UNROLL_MS = 600;
    var HIDE_MS = 400;
    var GAP_MS = 400;
    var RETRY_MS = 500;
    var SEEN_MS = 3000;
    var TEXT_MAX = 90;
    var NAME_MAX = 20;
    var NAMES_MAX = 11;

    var REASONS = { contact: "contact", track_limits: "track limits", pit_lane: "a pit lane incident", unsafe: "unsafe driving", other: "an incident" };
    // Only what the room says and nothing in the career follows. The room module can't give penalties rightly yet.
    var RULINGS = [
        { id: "none", decision: "none", label: "No further action" },
        { id: "warning", decision: "warning", label: "Warning" },
        { id: "lap", decision: "lap_deleted", label: "Delete the lap", lap: true, career: true }
    ];

    function list(v) {
        return Array.isArray(v) ? v : [];
    }

    // The game reads [..] in a text as a key of its own.
    function clean(text, max) {
        var s = String(text === null || text === undefined ? "" : text).replace(/[\[\]]/g, "").replace(/\s+/g, " ").trim();
        return s.length > max ? s.slice(0, max - 1).trim() + "…" : s;
    }

    function joined(names) {
        if (names.length > 3)
            return names.length + " players";
        // The banner has the room between the timing tower and the buttons at the top.
        if (names.length > 1)
            names = names.map(function (n) { return clean(n, NAMES_MAX); });
        return names.length < 2 ? names.join("") : names.slice(0, -1).join(", ") + " and " + names[names.length - 1];
    }

    function plural(n, one, many) {
        return n + " " + (n === 1 ? one : many);
    }

    function facts(state) {
        var live = (state && state.room && state.live) || null;
        if (!live)
            return null;
        var people = {};
        var host = null;
        list(live.members).forEach(function (m) {
            people[m.id] = { id: m.id, name: clean(m.name, NAME_MAX) || "A player", team: typeof m.team === "number" ? m.team : null, on: m.connected !== false, watching: !!m.spectator, host: !!m.host };
            if (m.host)
                host = m.id;
        });
        var race = live.race || null;
        return {
            me: live.me,
            host: host,
            isHost: !!(people[live.me] && people[live.me].host),
            gate: !!(race && race.gate),
            racing: !!(race && race.session !== null && race.session !== undefined),
            people: people,
            rate: race && typeof race.rate === "number" ? race.rate : null,
            myAsk: race && typeof race.my_ask === "number" ? race.my_ask : null,
            asks: race ? list(race.asks) : [],
            pausedBy: race && race.paused && race.paused.by !== undefined ? race.paused.by : null,
            stands: live.paused ? live.paused.member || live.paused.name || "?" : null,
            standsName: live.paused ? clean(live.paused.name, NAME_MAX) : null
        };
    }

    // What changed between two looks at the room, as messages for this player.
    function changes(prev, next) {
        var out = [];
        if (!prev || !next || prev.me !== next.me)
            return out;
        var who = function (id) { return next.people[id] || prev.people[id] || { name: "A player", team: null }; };
        var say = function (kind, id, more) {
            var p = who(id);
            out.push(Object.assign({ kind: kind, person: id, name: p.name, team: p.team, watching: p.watching, host: p.host }, more || {}));
        };
        Object.keys(next.people).forEach(function (id) {
            var now = next.people[id];
            var was = prev.people[id];
            if (id === String(next.me))
                return;
            if (!was) {
                if (now.on)
                    say("joined", id);
            }
            else if (was.on && !now.on)
                say("lost", id);
            else if (!was.on && now.on)
                say("back", id);
        });
        Object.keys(prev.people).forEach(function (id) {
            if (!next.people[id] && id !== String(next.me))
                say("left", id);
        });
        if (next.host !== null && !next.isHost && prev.rate !== null && next.rate !== null && prev.rate !== next.rate)
            say("rate", next.host, { rate: next.rate, from: prev.rate, asked: prev.myAsk === next.rate });
        if (prev.pausedBy !== next.pausedBy) {
            var by = next.pausedBy !== null ? next.pausedBy : prev.pausedBy;
            if (by !== next.me)
                say("pause", by, { paused: next.pausedBy !== null });
        }
        if (next.stands !== null && prev.stands !== next.stands && next.stands !== next.me)
            say("stands", next.stands, next.people[next.stands] ? null : { name: next.standsName || "A player" });
        if (next.isHost)
            next.asks.forEach(function (a) {
                var same = prev.asks.some(function (b) { return b.member === a.member && b.rate === a.rate; });
                if (!same && a.rate !== next.rate)
                    say("ask", a.member, { rate: a.rate });
            });
        return out;
    }

    function rulingText(body, driver) {
        var name = clean(driver, NAME_MAX) || (body.car >= 0 ? "Car " + body.car : "The driver");
        var said = {
            none: "no further action",
            warning: "warning",
            time_penalty: (body.seconds || 0) + " second penalty",
            drive_through: "drive-through penalty",
            stop_go: "stop-go penalty",
            position_drop: "grid drop, " + plural(body.grid_places || 0, "place", "places"),
            lap_deleted: "lap " + (body.lap || "") + " deleted" + (body.strikes ? ", strike " + body.strikes : ""),
            disqualified: "disqualified"
        }[body.decision];
        return name + ": " + (said || "a decision was made");
    }

    function rulingOffer(body, driver) {
        var name = clean(driver, NAME_MAX) || "Car " + body.car;
        return {
            none: "No further action for " + name,
            warning: "Warn " + name,
            lap_deleted: "Delete lap " + body.lap + " of " + name
        }[body.decision];
    }

    function topicMessage(t, isHost, driverOf) {
        var body = (t && t.body) || {};
        var id = "topic-" + (t && t.id);
        if (body.red_flag || body.weekend)
            return null;
        switch (t && t.topic) {
            case "racecontrol.decision":
                return { kind: "decision", id: id, text: rulingText(body, driverOf(body)) };
            case "racecontrol.fia":
                return body.text ? { kind: "fia", id: id, text: body.text } : null;
            case "racecontrol.proposal":
                return isHost ? { kind: "report", id: id, text: body.text || "An incident to look at" } : null;
            case "racecontrol.report":
                return isHost ? { kind: "report", id: id, text: clean(t.from, NAME_MAX) + " reports " + (REASONS[body.kind] || REASONS.other) + (body.lap ? ", lap " + body.lap : "") } : null;
            default:
                return null;
        }
    }

    // One message per session, when little is left. `s` is std.race.session.
    function ending(s) {
        if (!s || !s.inSession || s.state !== "active" || s.redFlag)
            return null;
        if (s.kind === "race" || s.kind === "sprint") {
            var left = s.totalLaps && s.lap ? s.totalLaps - s.lap + 1 : null;
            return left !== null && left > 1 && left <= 3 && s.totalLaps > 5 ? { kind: "ending", text: left + " laps to go" } : null;
        }
        var t = s.timeRemaining;
        if (typeof t !== "number" || t <= 20 || t > 120)
            return null;
        var min = Math.ceil(t / 60);
        return { kind: "ending", text: (clean(s.acronym || s.label, 24) || "Session") + " ends in " + plural(min, "minute", "minutes") };
    }

    var OPPOSITE = { lost: "back", back: "lost" };
    var CROWD = { lost: 1, back: 1, joined: 1, left: 1 };

    function createQueue() {
        var items = [];
        var serial = 0;

        function find(kind) {
            return items.filter(function (x) { return x.kind === kind; })[0] || null;
        }

        function drop(item) {
            items = items.filter(function (x) { return x !== item; });
        }

        function pushPerson(m, now) {
            var other = OPPOSITE[m.kind] && find(OPPOSITE[m.kind]);
            if (other && other.people.some(function (p) { return p.id === m.person; })) {
                other.people = other.people.filter(function (p) { return p.id !== m.person; });
                if (!other.people.length)
                    drop(other);
                return false;
            }
            var same = find(m.kind);
            var person = { id: m.person, name: m.name, team: m.team, host: m.host, watching: m.watching };
            if (!same)
                items.push({ n: ++serial, kind: m.kind, people: [person], at: now });
            else if (!same.people.some(function (p) { return p.id === m.person; }))
                same.people.push(person);
            return true;
        }

        return {
            // False when the message cancels one that nobody has seen yet, or repeats one.
            push: function (m, now) {
                if (!KINDS[m.kind])
                    return false;
                if (CROWD[m.kind])
                    return pushPerson(m, now);
                var old = find(m.kind);
                if (m.kind === "pause" && old) {
                    drop(old);
                    if (old.paused !== m.paused)
                        return false;
                }
                if (m.kind === "rate" && old) {
                    drop(old);
                    if (old.from === m.rate)
                        return false;
                    m = Object.assign({}, m, { from: old.from });
                }
                if (m.kind === "ask")
                    items = items.filter(function (x) { return x.kind !== "ask" || x.person !== m.person; });
                if (m.kind === "report" && old) {
                    old.count = (old.count || 1) + 1;
                    return true;
                }
                if (m.kind === "ending" || m.kind === "stands")
                    drop(old);
                if (m.id && items.some(function (x) { return x.id === m.id; }))
                    return false;
                items.push(Object.assign({}, m, { n: ++serial, at: now }));
                if (items.length > QUEUE_MAX)
                    drop(items.slice().sort(function (a, b) { return KINDS[b.kind].rank - KINDS[a.kind].rank || a.n - b.n; })[0]);
                return true;
            },
            again: function (item) {
                items.push(item);
            },
            next: function (now) {
                items = items.filter(function (x) { return now - x.at <= KINDS[x.kind].ttl; });
                var best = items.slice().sort(function (a, b) { return KINDS[a.kind].rank - KINDS[b.kind].rank || a.n - b.n; })[0] || null;
                drop(best);
                return best;
            },
            size: function () { return items.length; },
            clear: function () { items = []; }
        };
    }

    // The two parts of the banner. `team` null and `official` true: the game's own race control look.
    function compose(item) {
        var official = { title: null, official: true, team: null };
        if (CROWD[item.kind]) {
            var one = item.people.length === 1 ? item.people[0] : null;
            var text = {
                lost: one && one.host ? "Lost the connection. The room waits" : one && one.watching ? "Lost the connection" : "Lost the connection. The AI drives on",
                back: one && one.watching ? "Is watching again" : one ? "Is back" : "Are back",
                joined: one && one.watching ? "Is watching" : "Joined the room",
                left: "Left the room"
            }[item.kind];
            return { title: joined(item.people.map(function (p) { return p.name; })), team: one ? one.team : null, official: false, text: text };
        }
        if (item.kind === "pause")
            return { title: item.name, team: item.team, official: false, text: item.paused ? "Paused the race for everyone" : "Started the race again" };
        if (item.kind === "stands")
            return { title: item.name, team: item.team, official: false, text: "Their game isn't ready. The room waits" };
        if (item.kind === "rate")
            return { title: item.name, team: item.team, official: false, text: "Speed " + item.rate + "x" + (item.asked ? ", as you asked" : "") };
        if (item.kind === "ask")
            return { title: item.name, team: item.team, official: false, text: "Asks for " + item.rate + "x" };
        if (item.kind === "report" && item.count > 1)
            return Object.assign(official, { text: item.count + " new cases for the stewards" });
        return Object.assign(official, { text: clean(item.text, TEXT_MAX) });
    }

    // Shows one message at a time. io: now(), later(ms, fn) -> cancel, busy() (the game shows its own), draw(shown|null).
    function createStage(queue, io) {
        var current = null;
        var timers = [];
        var wait = null;
        var stopped = false;

        function later(ms, fn) {
            timers.push(io.later(ms, fn));
        }

        function clearTimers() {
            timers.forEach(function (cancel) { cancel(); });
            timers = [];
        }

        function rest(ms) {
            if (wait)
                wait();
            wait = io.later(ms, function () { wait = null; poke(); });
        }

        function phase(name) {
            current.phase = name;
            io.draw(current);
        }

        function leave() {
            clearTimers();
            current = null;
            io.draw(null);
            if (queue.size())
                rest(GAP_MS);
        }

        function hide() {
            clearTimers();
            phase("hide");
            later(HIDE_MS, leave);
        }

        function poke() {
            if (stopped || current || wait || !queue.size())
                return;
            if (io.busy())
                return rest(RETRY_MS);
            var item = queue.next(io.now());
            if (!item)
                return;
            current = { item: item, view: compose(item), since: io.now(), phase: "show" };
            io.draw(current);
            later(UNROLL_MS, function () { phase("unroll"); });
            later(KINDS[item.kind].ms - HIDE_MS, hide);
        }

        return {
            say: function (m) {
                if (stopped || !queue.push(m, io.now()))
                    return;
                var shown = current && current.phase !== "hide" ? current.item : null;
                if (shown && (shown.kind === m.kind && (m.kind === "pause" || m.kind === "rate") || KINDS[m.kind].rank <= OFFICIAL_RANK && KINDS[shown.kind].rank > KINDS.lost.rank))
                    hide();
                poke();
            },
            // The game has a message: ours goes now. A ruling cut short comes back once.
            yieldNow: function () {
                if (current) {
                    var item = current.item;
                    var cut = io.now() - current.since < SEEN_MS && KINDS[item.kind].rank <= KINDS.lost.rank && !item.again;
                    clearTimers();
                    current = null;
                    io.draw(null);
                    if (cut)
                        queue.again(Object.assign(item, { again: true }));
                }
                if (queue.size())
                    rest(RETRY_MS);
            },
            poke: poke,
            stop: function () {
                stopped = true;
                clearTimers();
                if (wait)
                    wait();
                wait = null;
                queue.clear();
                if (current) {
                    current = null;
                    io.draw(null);
                }
            }
        };
    }

    // The incidents the host has not ruled on, oldest first.
    function openCases(topics, dismissed) {
        var out = [];
        list(topics).forEach(function (t) {
            var b = t.body || {};
            if (t.topic === "racecontrol.report" && !b.red_flag)
                out.push({ key: "r" + t.id, topic: t.id, report: b.id, car: b.car, lap: b.lap || null, driver: null, text: clean(t.from, NAME_MAX) + " reports " + (REASONS[b.kind] || REASONS.other), note: clean(b.text, 200) });
            else if (t.topic === "racecontrol.proposal")
                out.push({ key: "p" + t.id, topic: t.id, report: null, car: null, lap: null, driver: b.driver, race: b.race, text: clean(b.text, 120) || "An incident to look at", note: "" });
            else if (t.topic === "racecontrol.decision")
                out = out.filter(function (c) {
                    if (c.report !== null)
                        return !(b.report === c.report && b.car === c.car);
                    return !(b.driver === c.driver && b.decision === "time_penalty");
                });
        });
        return out.filter(function (c) { return !(dismissed && dismissed[c.key]); });
    }

    // A deleted lap names the career's race and driver.
    function rulingsFor(target, race) {
        var career = !!target && target.driver !== null && target.driver !== undefined && race !== null && race !== undefined;
        return RULINGS.filter(function (r) { return (!r.career || career) && (!r.lap || !!(target && target.lap)); });
    }

    function rulingBody(target, ruling, race) {
        var body = { report: target.report === undefined ? null : target.report, car: target.car, decision: ruling.decision };
        if (ruling.career) {
            body.race = race;
            body.driver = target.driver;
        }
        if (ruling.lap)
            body.lap = target.lap;
        return body;
    }

    // What waits for the host. Pause and speed are the game's own controls; the room follows them.
    function panelModel(state, session, dismissed) {
        var live = (state && state.live) || {};
        var race = live.race || {};
        var names = {};
        list(live.members).forEach(function (m) { names[m.id] = clean(m.name, NAME_MAX); });
        var laps = session && session.totalLaps ? "lap " + (session.lap || 0) + " of " + session.totalLaps : null;
        return {
            sub: session && session.inSession ? [clean(session.label || session.stageName, 30), laps].filter(Boolean).join(", ") : "",
            cases: openCases(state && state.topics, dismissed),
            asks: list(race.asks).filter(function (a) { return a.rate !== race.rate && elsewhere.indexOf("ask") < 0; }).map(function (a) {
                return { id: a.member, name: names[a.member] || "A player", rate: a.rate };
            })
        };
    }

    var model = {
        KINDS: KINDS, RULINGS: RULINGS, facts: facts, changes: changes, topicMessage: topicMessage, ending: ending,
        createQueue: createQueue, compose: compose, createStage: createStage, openCases: openCases, rulingsFor: rulingsFor,
        rulingBody: rulingBody, rulingText: rulingText, rulingOffer: rulingOffer, panelModel: panelModel, clean: clean
    };

    function Banner(props) {
        var h = Kit.h;
        var shown = props.shown;
        if (!shown)
            return null;
        var v = shown.view;
        var mod = "accent " + shown.phase;
        var c = function (part) { return "RaceControlNotification_" + part + " " + mod; };
        var colour = v.team ? Kit.teamColour(v.team) : null;
        var fill = colour ? { backgroundColor: colour.fill } : undefined;
        var Texture = props.Texture;
        return h("div", { className: "mp-rc-place" },
            h("div", { key: shown.item.n, className: c("root") },
                h("div", { className: c("glassBorder") }),
                h("div", { className: c("container") },
                    h("div", { className: c("right") },
                        h("div", { className: c("rightBackgroundColor") }),
                        h("div", { className: c("rightBackground") }),
                        h("div", { className: c("label") }, v.text)),
                    h("div", { className: c("left"), style: fill },
                        h("div", { className: c("leftBackground"), style: fill }),
                        h("div", { className: "RaceControlNotification_titleContainer" },
                            h("div", { className: c("title"), style: { color: colour ? colour.ink : "#F7F4F1" } }, v.official ? props.official : v.title))),
                    v.official || v.team ? h("div", { className: c("iconFrame"), style: fill },
                        v.official
                            ? Texture ? h(Texture, { rootClassName: c("icon"), src: "Logos/FIA" }) : null
                            : h(Kit.TeamMark, { team: v.team, size: "s", onTeam: true })) : null)));
    }

    function Entry(props) {
        return props.on ? Kit.h("div", { className: "mp-rc-entry" },
            Kit.h(Kit.IconButton, { icon: "penalty", modifiers: "UtilityBar_button options darkBorder tabStyle fullOpacity border", count: props.count, onSelect: props.open })) : null;
    }

    function buildPanel(std, store, act, tools) {
        var h = Kit.h;

        // One step at a time: what waits, then the driver, then the decision.
        class RaceControlPanel extends std.preact.Component {
            constructor(props) {
                super(props);
                this.state = { step: "reports", target: null, ruling: null, sending: false, said: null, wrong: false, dismissed: {} };
                tools.shown(this);
            }

            componentWillUnmount() {
                this.gone = true;
            }

            // One step back. False when there is none.
            back() {
                var st = this.state;
                if (st.step === "reports")
                    return false;
                var step = st.step === "decision" && !st.target.direct ? "driver" : "reports";
                this.setState({ step: step, target: null, ruling: null, said: null });
                return true;
            }

            send(promise, done) {
                var self = this;
                self.setState({ sending: true, said: null });
                Promise.resolve(promise).then(null, function () { return null; }).then(function (r) {
                    if (self.gone)
                        return;
                    if (r && r.ok)
                        self.setState(Object.assign({ sending: false, wrong: false }, done));
                    else
                        self.setState({ sending: false, wrong: true, said: (r && r.reason) || "That didn't work. Try again." });
                });
            }

            cars() {
                return list(std.race.cars).map(function (car) {
                    var d = car.driver || {};
                    return { key: "c" + car.carId, report: null, car: car.carId, team: car.teamId, lap: null, code: clean(d.code, 4) || String(car.carId), name: clean(d.lastName || d.fullName, NAME_MAX), driver: d.staffId === undefined ? null : d.staffId };
                });
            }

            choose(car, about) {
                this.setState({ step: "decision", target: Object.assign({}, car, about), ruling: null, said: null });
            }

            chooseCase(c) {
                var about = { key: c.key, report: c.report, lap: c.lap, race: c.race, proposed: c.report === null, text: c.text + (c.lap ? ", lap " + c.lap : ""), direct: true };
                var car = this.cars().filter(function (x) { return c.car !== null ? x.car === c.car : x.driver === c.driver; })[0];
                if (car)
                    this.choose(car, about);
                else
                    this.setState({ said: "That car isn't in this session.", wrong: true });
            }

            reports(m) {
                var self = this;
                var busy = self.state.sending;
                return h("div", { key: "reports", className: "mp-rc-step" },
                    m.cases.length || m.asks.length ? h("div", { className: "mp-rc-list" },
                        m.cases.map(function (c) {
                            return h(Kit.Row, { key: c.key, size: "m", title: c.text + (c.lap ? ", lap " + c.lap : ""), note: c.note || null, onSelect: function () { self.chooseCase(c); } });
                        }),
                        m.asks.map(function (a) {
                            return h(Kit.Row, { key: "ask" + a.id, size: "m", title: a.name + " asks for " + a.rate + "x",
                                end: h(Kit.Button, { label: "Set " + a.rate + "x", disabled: busy, onSelect: function () { self.send(act.rate({ rate: a.rate }), {}); } }) });
                        })) : h(Kit.Text, { dim: true }, "No reports."),
                    h("div", { className: "mp-rc-foot" },
                        h(Kit.Button, { label: "Choose a driver", onSelect: function () { self.setState({ step: "driver", said: null }); } })));
            }

            drivers() {
                var self = this;
                return h("div", { key: "driver", className: "mp-rc-step mp-rc-tiles" }, self.cars().map(function (c) {
                    return h("div", { key: c.key, className: "mp-rc-tile-car" },
                        h(Kit.Tile, { label: c.code, team: c.team, onSelect: function () { self.choose(c); } }));
                }));
            }

            decision() {
                var self = this;
                var st = self.state;
                var target = st.target;
                var known = store.get().racecontrol;
                var entrants = known && known.entrants;
                var race = target.race !== undefined ? target.race : entrants && entrants.race !== undefined ? entrants.race : null;
                var rulings = rulingsFor(target, race);
                var chosen = rulings.filter(function (r) { return r.id === st.ruling; })[0] || null;
                var body = chosen ? rulingBody(target, chosen, race) : null;
                var without = function (c) {
                    var gone = Object.assign({}, st.dismissed);
                    gone[c.key] = true;
                    return gone;
                };
                return h("div", { key: "decision", className: "mp-rc-step" },
                    h("div", { className: "mp-rc-tiles" }, rulings.map(function (r) {
                        return h("div", { key: r.id, className: "mp-rc-tile-ruling" },
                            h(Kit.Tile, { label: r.label, selected: chosen === r, onSelect: function () { self.setState({ ruling: r.id, said: null }); } }));
                    })),
                    h("div", { className: "mp-rc-foot" },
                        target.proposed ? h(Kit.Button, { key: "dismiss", label: "Dismiss", onSelect: function () {
                            self.setState({ step: "reports", target: null, ruling: null, dismissed: without(target) });
                        } }) : null,
                        h(Kit.Button, { key: "send", label: body ? rulingOffer(body, target.name) : "Choose a decision", disabled: !body || st.sending,
                            kind: "main",
                            onSelect: function () {
                                self.send(act.topic({ topic: "racecontrol.decision", body: body }), { step: "reports", target: null, ruling: null, dismissed: target.proposed ? without(target) : st.dismissed, said: rulingText(body, target.name) });
                            } })),
                    h(Kit.Text, { size: "s", dim: true }, "Only a message to everyone. The results stay as they are."));
            }

            render() {
                var self = this;
                var st = self.state;
                var m = panelModel(store.get(), std.race.session, st.dismissed);
                var sub = st.step === "driver" ? "Choose a driver" : st.step === "decision" ? st.target.text || "Choose a decision" : m.sub;
                return h("div", { className: "mp-rc-panel" },
                    h(Kit.Panel, { title: st.step === "decision" ? st.target.name || st.target.code : "Race control", sub: sub, width: "38rem",
                        onBack: st.step === "reports" ? null : function () { self.back(); }, onClose: tools.close },
                        st.step === "driver" ? self.drivers() : st.step === "decision" ? self.decision() : self.reports(m),
                        st.said ? h("div", { key: "said", className: "mp-rc-said" }, h(Kit.Text, { tone: st.wrong ? "lost" : "ready" }, st.said)) : null));
            }
        }

        return RaceControlPanel;
    }

    var shownPanels = 0;

    // For others in the race view that give way while the panel is there.
    function isOpen() {
        return shownPanels > 0;
    }

    function mount(std, store, act) {
        if (!std.screen || std.screen.view !== "RaceWeekend")
            return function () { };
        var release = Kit.use(std);
        var alive = true;
        var undo = [];
        var Texture = null;
        var hiddenUi = false;
        var loaded = false;
        var official = "Race control";
        var gameUntil = 0;
        var before = facts(store.get());
        var endingFor = null;
        var page = null;
        var Panel = null;
        var panel = null;
        var asked = null;

        function off(handle) {
            undo.push(function () {
                if (typeof handle === "function")
                    handle();
                else if (handle && handle.remove)
                    handle.remove();
            });
        }

        // Only game scripts that are already loaded. Asking for one that isn't, such as RaceView, loads hundreds more, and when one of
        // them is missing the game's require.js sends the error around its circular imports until the stack is full.
        var wanted = [];
        function late(paths, fn) {
            wanted.push({ paths: [].concat(paths), fn: fn });
        }

        function meet() {
            if (!wanted.length || !std.game || typeof std.game.peek !== "function")
                return;
            wanted = wanted.filter(function (w) {
                try {
                    var got = w.paths.map(function (path) { return std.game.peek(path); });
                    if (!got.every(Boolean))
                        return true;
                    w.fn.apply(null, got);
                }
                catch (e) { std.log.warn("race control: " + w.paths[0] + ": " + e); }
                return false;
            });
        }

        // The game draws an empty div while it has nothing to say.
        function gameSpeaks() {
            if (Date.now() < gameUntil || hiddenUi)
                return true;
            // A toast reaches into the banner, and a line of ours may have the place while a page of the game is open.
            return Place.bannerUp() || Place.toastUp() || Place.lineOnPage() || !!document.querySelector(".PitOptionsRedFlagModal_content");
        }

        var banner = std.ui.mount("raceweekend", Banner, { shown: null, Texture: null, official: official }, { live: false });
        off(banner);
        var stage = createStage(createQueue(), {
            now: function () { return Date.now(); },
            later: function (ms, fn) {
                var t = setTimeout(function () {
                    if (!alive)
                        return;
                    try { fn(); }
                    catch (e) { std.log.error("race control banner", e); }
                }, ms);
                return function () { clearTimeout(t); };
            },
            busy: gameSpeaks,
            draw: function (shown) {
                banner.update({ shown: shown ? Object.assign({}, shown) : null, Texture: Texture, official: official });
                if (shown && shown.phase === "show")
                    sound("fadeIn");
                else if (shown && shown.phase === "unroll")
                    sound("unroll");
                else if (shown && shown.phase === "hide")
                    sound("fadeOut");
            }
        });
        undo.push(stage.stop);

        // The sound of the game's own race control banner.
        function sound(outcome) {
            var audio = std.game && std.game.peek ? std.game.peek("common/core/Audio") : null;
            try {
                if (audio && audio.sendEvent)
                    audio.sendEvent(outcome === "fadeOut" ? "hide" : "show", "DRSEnabledNotification", outcome);
            }
            catch (e) { }
        }

        function inSession(f) {
            var s = std.race && std.race.session;
            return !!(f && f.racing) || !!(s && s.inSession);
        }

        var engine = std.game && std.game.engine;
        if (engine) {
            off(engine.on("OnNotificationChanged", function (context) {
                if (!context)
                    return;
                gameUntil = Date.now() + RETRY_MS;
                stage.yieldNow();
            }));
            off(engine.on("NotificationEnded", function () { stage.poke(); }));
        }

        off(store.watch(facts, function (next) {
            var said = changes(before, next);
            before = next;
            if (inSession(next))
                said.filter(function (m) { return elsewhere.indexOf(m.kind) < 0; }).forEach(stage.say);
            entry.update(entryProps());
        }));
        if (store.on)
            off(store.on("topic", function (t, info) {
                if (info && info.old)
                    return;
                var m = topicMessage(t, !!(before && before.isHost), driverOf);
                if (m)
                    stage.say(m);
                entry.update(entryProps());
            }));

        function driverOf(body) {
            var car = null;
            list(std.race && std.race.cars).forEach(function (c) {
                var staff = c.driver ? c.driver.staffId : null;
                if (body.driver !== undefined && body.driver !== null ? staff === body.driver : c.carId === body.car)
                    car = c;
            });
            return car && car.driver ? car.driver.lastName || car.driver.fullName : null;
        }

        off(std.events.on("screen", function () { close(); }));

        var looks = 0;
        var seenAt = null;
        off(std.events.on("poll", function () {
            looks += 1;
            if (Place.toastUp())
                stage.yieldNow();
            var where = Place.view(std);
            if (where !== seenAt) {
                seenAt = where;
                if (page && where === "page")
                    close();
                entry.update(entryProps());
            }
            if (looks % 4)
                return;
            meet();
            var s = std.race && std.race.session;
            var on = !!(s && s.inSession);
            if (page && !on)
                close();
            if (!on)
                endingFor = null;
            else if (endingFor !== s.stage) {
                var m = before ? ending(s) : null;
                if (m) {
                    endingFor = s.stage;
                    stage.say(m);
                }
            }
            if (on !== asked) {
                asked = on;
                entry.update(entryProps());
            }
        }));

        late("project/components/Texture", function (m) { Texture = m.Texture || null; });
        late("common/core/Localisation", function (m) {
            var text = m.translate ? m.translate("[NOTIFICATIONS_RACE_CONTROL]") : null;
            if (text && text.indexOf("NOTIFICATIONS_") < 0)
                official = text;
        });
        late(RW + "RaceView", function (m) {
            var signal = m.onRaceScreenshotView;
            if (!signal || !signal.add)
                return;
            var seen = function (hide) {
                hiddenUi = !!hide;
                if (hiddenUi)
                    stage.yieldNow();
                entry.update(entryProps());
            };
            signal.add(seen);
            off(function () { signal.remove(seen); });
        });
        var heard = false;
        if (std.wayOut)
            std.wayOut(function () { return !!page && !heard; }, close);
        late(["common/core/Input", "common/core/InputTypes"], function (input, types) {
            var signal = input.onShouldBlockInput;
            var cancel = types.InputName && types.InputName.Cancel;
            if (!signal || cancel === undefined)
                return;
            heard = true;
            var back = function (e) {
                if (!page || !e || e.inputName !== cancel)
                    return false;
                if (!e.button || !e.button.isPressed || e.button.isPressed()) {
                    if (!panel || !panel.back())
                        close();
                }
                return true;
            };
            signal.add(back);
            off(function () { signal.remove(back); });
        });

        function open() {
            if (page || !Kit.Panel || !before || !before.isHost || !inSession(before))
                return;
            Place.opening("race");
            if (!Panel)
                Panel = buildPanel(std, store, act, { close: close, shown: function (p) { panel = p; } });
            if (act.entrants)
                Promise.resolve(act.entrants()).then(null, function () { return null; });
            meet();
            page = std.ui.mount("weekend", Panel, {}, { every: 500 });
            shownPanels += 1;
            entry.update(entryProps());
        }

        function close() {
            if (!page)
                return;
            page.remove();
            page = null;
            shownPanels -= 1;
            panel = null;
            entry.update(entryProps());
        }

        function entryProps() {
            var state = store.get();
            var host = !!(before && before.isHost);
            var s = std.race && std.race.session;
            return { on: host && !!Kit.Panel && !page && !hiddenUi && Place.view(std) !== "page" && !!(s && s.inSession), count: host ? openCases(state && state.topics).length + (elsewhere.indexOf("ask") < 0 ? before.asks.length : 0) : 0, loaded: loaded, open: open };
        }

        var entry = std.ui.mount("weekend", Entry, entryProps(), { live: false });
        off(entry);
        // The button may be drawn before the game's components are there. Nothing else redraws it in a quiet room, and the
        // game's Preact skips a redraw with equal props.
        Kit.ready().then(function () {
            loaded = true;
            if (alive)
                entry.update(entryProps());
        });
        undo.push(Place.panel("race", close));
        meet();

        function remove() {
            if (!alive)
                return;
            close();
            alive = false;
            undo.reverse().forEach(function (fn) {
                try { fn(); }
                catch (e) { std.log.warn("race control: " + e); }
            });
            release();
        }

        return remove;
    }

    return { id: "race", model: model, mount: mount, isOpen: isOpen,
        speedSays: function (on) { elsewhere = ["pause", "stands"].concat(on ? ["rate", "ask"] : []); } };
});
