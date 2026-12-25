define(["./kit", "./motion", "./native", "./place", "./table"], function (Kit, Motion, Native, Place, Table) {
    "use strict";

    var TABLE = "project/modules/raceWeekend/postRaceSummary/PostRaceTable";
    var TABS = "project/components/TabBarWithInputIcons";
    var PANEL = "mp-rc-panel";
    var FEED = "race.puppet_feed";
    // The game's own parts the room's table is made of. Loading them also loads their stylesheets.
    var PARTS = {
        SortButtonDecorative: "project/components/SortButton",
        RacePositionLabel: "project/components/RacePositionLabel",
        TeamLabel: "project/components/TeamLabel",
        TeamColorIndicator: "project/components/TeamColorIndicator",
        SimpleButton: "project/components/SimpleButton",
        Tab: "common/components/Tab",
        PostRaceResultItem: "project/modules/raceWeekend/postRaceSummary/PostRaceResultItem"
    };
    var MOMENT_MS = 2400;
    var MOMENT_SHORT_MS = 1100;
    var QUEUE_MAX = 6;
    var COUNT_MS = 900;
    var CARS_MAX = 40;
    var ROWS = 10;
    var TABLES = Table.TABLES;
    // How often the host's page looks at its rows, and how long it waits to send the same ones again.
    var GIVE_MS = 1000;
    var RETRY_MS = 5000;
    // How long a table without a single time gives way to the words that the host's is on its way.
    var EMPTY_MS = 45000;
    var CHAMPIONSHIP = [1, 2];
    // The championship tables after a race: where the game keeps them, whose id a row has, and the part that draws a row.
    var STANDINGS = {
        1: { of: "drivers", list: "DriverStandings", id: "driverID", module: "project/modules/raceWeekend/postRaceSummary/PostRaceDriverItem", name: "PostRaceDriverItem", mine: "highlightedRow" },
        2: { of: "teams", list: "ConstructorStandings", id: "teamID", module: "project/modules/raceWeekend/postRaceSummary/PostRaceConstructorItem", name: "PostRaceConstructorItem", mine: "highlightedConstructor" }
    };
    var FILMS = ["RaceOutroCinematics", "RaceReactionsCinematics", "RaceHighlightsCinematics"];
    var STAGES = {
        1: "Practice 1", 2: "Practice 2", 4: "Practice 3", 5: "Qualifying 1", 6: "Qualifying 2", 7: "Qualifying 3", 9: "the race",
        12: "the sprint", 14: "Sprint Qualifying 1", 15: "Sprint Qualifying 2", 16: "Sprint Qualifying 3"
    };
    var ORDER = [1, 2, 4, 5, 6, 7, 9];
    var ORDER_SPRINT = [1, 14, 15, 16, 12, 5, 6, 7, 9];
    var OVER = ["chequered", "finishing", "finished"];
    var RACES = ["race", "sprint"];

    function list(v) {
        return Array.isArray(v) ? v : [];
    }

    function num(v) {
        return typeof v === "number" && isFinite(v) ? v : null;
    }

    function above0(v) {
        var n = num(v);
        return n !== null && n > 0 ? n : null;
    }

    function names(all) {
        return all.length < 3 ? all.join(" and ") : all.slice(0, -1).join(", ") + " and " + all[all.length - 1];
    }

    function lapText(seconds) {
        var s = above0(seconds);
        if (s === null)
            return "No time";
        var ms = Math.round(s * 1000);
        var rest = ms % 60000;
        return Math.floor(ms / 60000) + ":" + ("0" + Math.floor(rest / 1000)).slice(-2) + "." + ("00" + rest % 1000).slice(-3);
    }

    function live(state) {
        return (state && state.room && state.live) || null;
    }

    function members(state) {
        var l = live(state);
        return l ? list(l.members) : [];
    }

    function me(state) {
        var l = live(state);
        return l ? members(state).filter(function (m) { return m.id === l.me; })[0] || null : null;
    }

    function nameOf(m) {
        return (m && m.name) || "Player";
    }

    function drives(m) {
        return !m.spectator && typeof m.team === "number" && m.team > 0;
    }

    // Start places of the whole field, counted from 1. The game counts them from 0 in some lists and from 1 in others:
    // the lowest one tells. A field without a 0 or a 1 says nothing.
    function startPlaces(cars) {
        var out = {};
        var all = cars.map(function (c) { return num(c.start); });
        var low = Math.min.apply(null, all.filter(function (v) { return v !== null; }));
        if (low !== 0 && low !== 1)
            return out;
        cars.forEach(function (c, i) {
            if (all[i] !== null)
                out[c.driverId] = all[i] + 1 - low;
        });
        return out;
    }

    // Places by order, not by the number in the list, for the same reason.
    function placed(cars) {
        var starts = startPlaces(cars);
        return cars.filter(function (c) { return num(c.order) !== null; })
            .sort(function (a, b) { return a.order - b.order; })
            .map(function (c, i) {
                var start = starts[c.driverId];
                return Object.assign({}, c, { place: i + 1, change: start === undefined || c.out ? null : start - (i + 1) });
            });
    }

    function least(cars, key) {
        return cars.reduce(function (best, c) {
            return c[key] !== null && c[key] !== undefined && (best === null || c[key] < best) ? c[key] : best;
        }, null);
    }

    function compare(a, b, racing) {
        if (racing && (a.points || 0) !== (b.points || 0))
            return (b.points || 0) - (a.points || 0);
        if (a.best === b.best)
            return 0;
        if (a.best === null || b.best === null)
            return a.best === null ? 1 : -1;
        return a.best - b.best;
    }

    // Best of the room first. Points count in a race, then the better finish, as in the championship. Two players with
    // the same points and no car at the finish share a rank.
    function result(kind, cars, state) {
        var racing = RACES.indexOf(kind) >= 0;
        var field = placed(cars);
        var own = me(state);
        var absent = [];
        var players = [];
        members(state).forEach(function (m) {
            var mine = drives(m) ? field.filter(function (c) { return c.teamId === m.team; }) : [];
            if (!mine.length) {
                absent.push({ id: m.id, name: nameOf(m), why: m.spectator ? "spectating" : racing ? "no car in this race" : "no car in this session" });
                return;
            }
            var counted = mine.filter(function (c) { return racing ? !c.out : c.lap !== null; });
            var scored = mine.filter(function (c) { return c.points !== null; });
            players.push({
                id: m.id, name: nameOf(m), team: m.team, me: !!own && own.id === m.id, host: !!m.host, away: m.connected === false,
                cars: mine, best: least(counted, "place"), lap: least(mine, "lap"),
                points: racing && scored.length ? scored.reduce(function (sum, c) { return sum + c.points; }, 0) : null
            });
        });
        players = players.map(function (p, i) { return { p: p, i: i }; })
            .sort(function (a, b) { return compare(a.p, b.p, racing) || a.i - b.i; })
            .map(function (x) { return x.p; });
        var level = false;
        players.forEach(function (p, i) {
            var before = players[i - 1];
            p.rank = !racing && p.best === null ? null : before && compare(before, p, racing) === 0 ? before.rank : i + 1;
            if (racing && before && p.points && p.points === before.points)
                level = true;
        });
        // The whole field's, as in the game's own table: a violet lap must mean the same in both.
        var quickest = least(field, "lap");
        var first = players[0] && players[0].cars.filter(function (c) { return c.place === players[0].best; })[0];
        players.forEach(function (p) {
            p.cars = p.cars.map(function (c) {
                var gap = !racing && first && first.lap !== null && c.lap !== null && c !== first && c.part === first.part ? c.lap - first.lap : null;
                return Object.assign({}, c, { quickest: racing && c.lap !== null && c.lap === quickest, gap: gap !== null && gap >= 0 ? gap : null });
            });
        });
        return { racing: racing, players: players, absent: absent, level: level, scored: players.some(function (p) { return p.points !== null; }) };
    }

    // What the player may call final. The host's own game decides; a guest's result is final with
    // the host's order for that stage (live.final.order), or once this game has taken the host's career.
    function verdict(state, stage, order) {
        var own = me(state);
        if (!own || own.host)
            return "final";
        var o = order || {};
        var told = live(state).final;
        if (hostOrder(state, stage) || o.career || (told && told.stage === stage && told.career === true))
            return "final";
        if (live(state).host_left)
            return "gone";
        if (told && told.stage === stage)
            return told.state === "none" ? "missing" : "waiting";
        if (stage === null || stage === undefined || o.final === stage)
            return "waiting";
        return o.missing === stage ? "missing" : o.quiet ? "paused" : "waiting";
    }

    var HELD = {
        waiting: "Not final yet. Waiting for the host's result.",
        paused: "Not final yet. The host's game stands still.",
        missing: "Not final. The host's result didn't arrive. It counts and comes with the next career update."
    };
    var COMING = "Waiting for the host's result.";
    var CHECKED = {
        differs: "The host's result counts. It differs from what your game shows.",
        unknown: "The host's result counts. It couldn't be compared with what your game shows."
    };

    // For the banner, which has one line.
    function shortText(state, v) {
        if (v === "final")
            return null;
        if (v === "missing")
            return "Not final. The host's result didn't arrive.";
        if (v !== "gone")
            return HELD[v];
        var host = members(state).filter(function (m) { return m.host; })[0];
        return "Not final. " + (host ? nameOf(host) : "The host") + " is gone.";
    }

    // The words about a host who is gone are the connection line's (link.js).
    function heldText(state, v) {
        if (v !== "gone")
            return HELD[v];
        return shortText(state, v) + " The career is safe up to the last finished day, and the room goes on by itself when they are back.";
    }

    // The room names the host's cars by their number and team; `cars` are this game's of the same session. One car that
    // doesn't fit, or a driver named twice, and there is no order: a guess could name a wrong winner.
    function withDrivers(state, cars) {
        var told = (live(state) || {}).final;
        if (!told || !told.order)
            return state;
        var used = {};
        var rows = list(told.order).map(function (r) {
            var c = r && num(r.car) !== null ? list(cars).filter(function (x) { return x.carId === r.car; })[0] : null;
            if (!c || num(c.driverId) === null || num(r.team) === null || c.teamId !== r.team || used[c.driverId])
                return null;
            used[c.driverId] = true;
            return Object.assign({}, r, { driver: c.driverId });
        });
        var order = rows.length && rows.every(Boolean) ? rows : null;
        return Object.assign({}, state, { live: Object.assign({}, state.live, { final: Object.assign({}, told, { order: order }) }) });
    }

    function hostOrder(state, stage) {
        var told = (live(state) || {}).final;
        var rows = told && told.stage === stage && told.state === "final" ? list(told.order).filter(function (r) { return r && num(r.driver) !== null; }) : [];
        return rows.length ? rows : null;
    }

    // Whether this game's table says what the host's does: every driver in the same place, and the same points and
    // retirements where the host names them. Null without the host's order; a table that can't be read is never a match.
    function check(state, stage, cars) {
        var own = me(state);
        if (own && own.host)
            return "same";
        var rows = hostOrder(state, stage);
        var mine = placed(cars);
        if (!rows)
            return null;
        if (!mine.length)
            return "unknown";
        var same = rows.length === mine.length && rows.every(function (r, i) {
            var c = mine[i];
            return c.driverId === r.driver && (num(r.points) === null || c.points === null || r.points === c.points) && (r.out === undefined || (r.out || null) === c.out);
        });
        return same ? "same" : "differs";
    }

    // Until the host's order is here a guest's room result is the places in this game and nothing else.
    function placesOnly(cars) {
        return cars.map(function (c) { return Object.assign({}, c, { points: null, start: null }); });
    }

    // This game's cars with the host's result. Points and laps the host doesn't name are left open, since this game's own
    // may be wrong; who retired is this game's word until the host says otherwise.
    function hostCars(state, stage, cars) {
        var byId = {};
        cars.forEach(function (c) { byId[c.driverId] = c; });
        var rows = hostOrder(state, stage);
        // Half the points would add up to a wrong total.
        var scored = rows.every(function (r) { return num(r.points) !== null; });
        return rows.map(function (r, i) {
            var c = byId[r.driver];
            return c ? Object.assign({}, c, { order: i, points: scored ? r.points : null, out: r.out === undefined ? c.out : r.out || null, lap: above0(r.lap) }) : null;
        }).filter(Boolean);
    }

    // One step of the core's feed: which stage has its final order, which will get none, and whether the host stands still.
    function follow(order, feed, stage) {
        var o = Object.assign({ final: null, missing: null, quiet: false }, order || {});
        if (!feed)
            return o;
        o.quiet = feed.quiet === true && feed.state === "showing";
        if (stage === null || stage === undefined)
            return o;
        if (feed.state === "ended") {
            o.final = stage;
            o.missing = null;
        } else if ((feed.state === "failed" || feed.state === "holding") && o.final !== stage)
            o.missing = stage;
        else if (feed.state === "showing" || feed.state === "waiting") {
            if (o.final === stage) o.final = null;
            if (o.missing === stage) o.missing = null;
        }
        return o;
    }

    function trackLine(state, session, stage, order) {
        var own = me(state);
        if (!own || !session || !session.kind || OVER.indexOf(session.state) < 0)
            return null;
        if (own.host) {
            var guests = members(state).filter(function (m) { return !m.host && m.connected !== false; });
            return session.paused && guests.length ? "Your game is paused. " + names(guests.map(nameOf)) + (guests.length > 1 ? " wait" : " waits") + " for the final order." : null;
        }
        var v = verdict(state, stage, order);
        return v === "waiting" && session.state !== "finished" ? "Not final yet. Waiting for the last car." : shortText(state, v);
    }

    // Player cars that crossed the line since the last look. `seen` is null for a session that was already over when we
    // first saw it: its finishers are not news.
    function crossings(seen, cars, state, over) {
        var done = cars.filter(function (c) { return c.finished && c.status !== "dnf"; });
        var next = {};
        done.forEach(function (c) { next[c.carId] = true; });
        if (!seen)
            return { seen: over ? next : {}, fresh: [] };
        var own = me(state);
        var byTeam = {};
        members(state).forEach(function (m) { if (drives(m)) byTeam[m.team] = m; });
        var starts = startPlaces(cars.map(function (c) { return { driverId: c.driverId, start: c.startPosition }; }));
        var fresh = done.filter(function (c) { return !seen[c.carId] && byTeam[c.teamId]; }).map(function (c) {
            var m = byTeam[c.teamId];
            var start = starts[c.driverId];
            return {
                key: String(c.carId), name: nameOf(m), me: !!own && own.id === m.id, team: m.team, place: num(c.position),
                driver: (c.driver && (c.driver.lastName || c.driver.code)) || "", change: start === undefined || num(c.position) === null ? null : start - c.position
            };
        });
        return { seen: Object.assign({}, seen, next), fresh: fresh };
    }

    // Your own cars never drop out of the queue and go before the others that wait.
    function enqueue(queue, fresh) {
        var all = queue.concat(fresh);
        var own = all.filter(function (x) { return x.me; });
        var others = all.filter(function (x) { return !x.me; });
        return own.concat(others.slice(0, Math.max(0, QUEUE_MAX - own.length)));
    }

    function changeText(n) {
        if (n === null || n === undefined)
            return "";
        if (n === 0)
            return "same place as on the grid";
        return Math.abs(n) + (Math.abs(n) === 1 ? " place " : " places ") + (n > 0 ? "won" : "lost");
    }

    function nextStage(stage, order, sprint) {
        var known = list(order).filter(function (s) { return !!STAGES[s]; });
        if (known.indexOf(stage) < 0)
            known = sprint ? ORDER_SPRINT : ORDER;
        var at = known.indexOf(stage);
        return at >= 0 && at + 1 < known.length ? known[at + 1] : null;
    }

    // Who the others still wait for. The room says it for the results (`looking`) or while a session start is held.
    function lookingLine(state) {
        var l = live(state);
        if (!l)
            return null;
        var own = l.me;
        var pick = function (ids) {
            return members(state).filter(function (m) { return m.id !== own && m.connected !== false && ids.indexOf(m.id) >= 0; }).map(nameOf);
        };
        if (Array.isArray(l.looking)) {
            var still = pick(l.looking);
            return still.length ? "Still looking: " + names(still) + "." : "Nobody else is still looking.";
        }
        var gate = l.race && l.race.gate;
        var held = gate ? pick(list(gate.waiting_for)) : [];
        return held.length ? "The next session waits for " + names(held) + "." : null;
    }

    // One championship table of this game, best first: [id, points, points of this race, places won] a row.
    function championship(std, type) {
        var s = STANDINGS[type];
        var at = ["RaceSim", "PostRace", s.list];
        return list(std.game.data.children(at, { prop: s.id, limit: CARS_MAX })).map(function (key) {
            return std.game.data.getMany(at.concat(String(key)), [s.id, "currentPosition", "currentPoints", "pointGain", "positionChange"]);
        }).filter(function (v) { return num(v[s.id]) !== null && num(v.currentPosition) !== null; })
            .sort(function (a, b) { return a.currentPosition - b.currentPosition; })
            .map(function (v) { return [v[s.id], v.currentPoints, v.pointGain, v.positionChange].map(function (n) { return Math.round(num(n) || 0); }); });
    }

    function toldTable(state, type) {
        var race = (live(state) || {}).race;
        var tables = race && race.together && race.together.tables;
        return tables ? list(tables[STANDINGS[type].of]) : [];
    }

    // The host's table, or null while it isn't known or isn't about the same drivers or teams as this game's.
    function hostTable(state, type, own) {
        var rows = toldTable(state, type);
        var ids = function (all) { return all.map(function (r) { return r[0]; }).sort(function (a, b) { return a - b; }).join(); };
        return rows.length && ids(rows) === ids(own) ? rows : null;
    }

    // The host's result for a table: the rows of its own page, or what its order alone gives. Null on the host's own computer,
    // without a word from it, with a driver this game doesn't have, and where this game's table says the same already.
    function hostResult(state, type, own, knows) {
        var player = me(state);
        var race = (live(state) || {}).race;
        if (!player || player.host || !TABLES[type])
            return null;
        var rows = Table.unpack(type, race && race.result);
        if (rows && rows.every(function (r) { return knows(r.id); }))
            return { type: type, rows: rows, full: true };
        rows = Table.fromOrder(type, hostOrder(state, TABLES[type].stage), own);
        return rows ? { type: type, rows: rows, full: false } : null;
    }

    // The same rows as the room's result counts them.
    function carsOf(std, type, rows) {
        var part = TABLES[type].part || 0;
        return rows.map(function (r, i) {
            var d = std.race.driver(r.id);
            var upTo = r.gone > 0 && r.gone < part ? r.gone : part;
            return {
                driverId: r.id, teamId: d ? d.teamId : null, code: (d && (d.code || d.lastName)) || "", driver: (d && (d.lastName || d.code)) || "",
                order: i, start: num(r.start), lap: above0(r.lap === undefined ? r["q" + upTo] : r.lap), laps: r.laps, points: num(r.points),
                out: r.out === 2 ? "disqualified" : r.out && !r.gone ? "retired" : null, part: r.gone === undefined ? part : upTo, eliminated: r.gone > 0 && r.gone <= part ? r.gone : null
            };
        });
    }

    function readResult(std, table) {
        var data = std.game.data;
        var post = ["RaceSim", "PostRace"];
        var rows = function (path, props) {
            var at = post.concat(path);
            return list(data.children(at, { prop: "driverID", limit: CARS_MAX })).map(function (key) {
                return data.getMany(at.concat(String(key)), props);
            }).filter(function (v) { return num(v.driverID) !== null; });
        };
        var car = function (v, extra) {
            var d = std.race.driver(v.driverID);
            return Object.assign({
                driverId: v.driverID, teamId: d ? d.teamId : null, code: (d && (d.code || d.lastName)) || "", driver: (d && (d.lastName || d.code)) || "",
                order: null, start: null, lap: null, laps: num(v.lapCount), points: null, out: null, part: table.part || 0, eliminated: null
            }, extra);
        };
        if (table.kind === "practice")
            return rows(["PracticeStandings", "P" + table.part], ["driverID", "position", "bestLapTime", "lapCount"]).map(function (v) {
                return car(v, { order: num(v.position), lap: above0(v.lapCount) ? above0(v.bestLapTime) : null });
            });
        if (table.kind === "qualifying" || table.kind === "sprint-qualifying")
            return rows([table.kind === "qualifying" ? "QualifyingStandings" : "SprintQualifyingStandings", "Standings"],
                ["driverID", "position", "lapCount", "eliminationStatus", "q1FastestLap", "q2FastestLap", "q3FastestLap"]).map(function (v) {
                var gone = num(v.eliminationStatus) || 0;
                var part = gone > 0 && gone < table.part ? gone : table.part;
                return car(v, { order: num(v.position), lap: above0(v["q" + part + "FastestLap"]), part: part, eliminated: gone > 0 && gone <= table.part ? gone : null });
            });
        var shown = function (id) { return std.race.carOfDriver(id) || {}; };
        if (table.kind === "sprint")
            return rows(["SprintStandings"], ["driverID", "position", "bestLapTime", "lapCount", "retired", "pointGain"]).map(function (v) {
                var c = shown(v.driverID);
                return car(v, { order: num(v.position), start: num(c.startPosition), lap: above0(v.bestLapTime), out: v.retired === true ? "retired" : null,
                    points: num(v.pointGain) !== null ? v.pointGain : num(c.points) });
            });
        var standings = {};
        rows(["DriverStandings"], ["driverID", "pointGain", "retiredFromRace"]).forEach(function (v) { standings[v.driverID] = v; });
        return rows(["PostRaceStandings"], ["driverID", "racePosition", "startingPosition", "bestLapTime", "lapCount", "isDisqualified", "pointGain"]).map(function (v) {
            var s = standings[v.driverID] || {};
            var points = [v.pointGain, s.pointGain, shown(v.driverID).points].map(num).filter(function (n) { return n !== null; });
            return car(v, { order: num(v.racePosition), start: num(v.startingPosition), lap: above0(v.bestLapTime), points: points.length ? points[0] : null,
                out: v.isDisqualified === true ? "disqualified" : s.retiredFromRace === true ? "retired" : null });
        });
    }

    // A row, a cell and a column head as the game's own results table draws them: its classes, its components.
    function draws(h, parts, r, sprint, plain) {
        var cell = function (name, more, body, ref) {
            return h("div", { key: name, className: Kit.cls("PostRaceResultItem_cell", name.split("-")[0], "f1m-finish-" + name, more), ref: ref }, body);
        };
        var carCell = function (c, i) {
            var name = "car-" + i;
            if (!c)
                return cell(name, null, "-");
            var code = h("div", { className: "f1m-finish-code" }, c.code);
            if (r.racing)
                return cell(name, c.out && "retired", [code, h(parts.RacePositionLabel, { currentPosition: c.place, positionChange: c.change === null ? undefined : c.change, retired: !!c.out })]);
            return cell(name, c.eliminated && "retired", [code,
                h("div", { className: "f1m-finish-place" }, c.lap === null ? "-" : String(c.place)),
                plain ? null : h("div", { className: "f1m-finish-lap" }, lapText(c.lap)),
                c.eliminated ? h("div", { className: "f1m-finish-part" }, (sprint ? "SQ" : "Q") + c.eliminated) : null]);
        };
        var row = function (key, me, body) {
            var mine = me ? "highlightedRow" : "";
            return h("div", { key: key, className: Kit.cls("PostRaceResultItem_root noBorder indented f1m-finish-row", mine) },
                body, h("div", { key: "border", className: Kit.cls("PostRaceResultItem_border", mine) }));
        };
        var who = function (name, team) {
            return cell("driver", null, [team ? h(parts.TeamColorIndicator, { rootClassName: "PostRaceResultItem_teamColor", teamID: team }) : null,
                h("div", { className: "PostRaceResultItem_driverName" }, name)]);
        };
        return {
            head: function () {
                var head = function (name, label) {
                    return h(parts.SortButtonDecorative, { label: label.charAt(0) === "[" ? label : Kit.model.gameText(label), rootClassName: "PostRaceTable_sortButton f1m-finish-" + name, modifiers: name.split("-")[0] });
                };
                return h("div", { className: "PostRaceTable_header f1m-finish-head" }, head("pos", "[POS_SYMBOL]"), head("driver", "Player"), head("constructor", "[CONSTRUCTOR_SINGULAR]"),
                    head("car-0", "Car 1"), head("car-1", "Car 2"), plain ? null : r.racing ? [head("best", "[POST_RACE_BEST]"), head("points", "[POINTS]")] : head("time", "[PRACTICE_GAP]"));
            },
            player: function (p, refs) {
                var quickest = p.cars.some(function (c) { return c.quickest; });
                var gap = p.cars.filter(function (c) { return c.place === p.best; }).map(function (c) { return c.gap; })[0];
                return row(p.id, p.me, [
                    cell("pos", "altBackground", p.rank === null ? "-" : String(p.rank)),
                    who(p.name, p.team),
                    cell("constructor", "altBackground", h(parts.TeamLabel, { showIcon: true, showIconBackground: true, teamID: p.team, modifiers: "header-18 opacity-50 ellipsis justifyLeft noIconBackground" })),
                    carCell(p.cars[0], 0), carCell(p.cars[1], 1),
                    plain ? null : r.racing ? cell("best", Kit.cls("altBackground", quickest && "bestTime"), p.lap === null ? "-" : lapText(p.lap)) : cell("time", "altBackground", gap ? "+" + gap.toFixed(3) : "-"),
                    r.racing && !plain ? cell("points", null, p.points ? String(p.points) : "-", function (el) { refs.total = el; }) : null
                ]);
            },
            absent: function (a) {
                return row(a.id, false, [cell("pos", "altBackground", "-"), who(a.name, null), cell("reason", "altBackground retired", a.why.charAt(0).toUpperCase() + a.why.slice(1))]);
            }
        };
    }

    function mount(std, store, act) {
        var h = Kit.h;
        var release = Kit.use(std);
        var on = true;
        var undo = [];
        var boards = [];
        var order = { final: null, missing: null, quiet: false };
        var counted = {};
        var opened = {};
        var looked = {};
        var parts = null;
        var tabbed = false;
        var cinema = false;
        var taking = false;
        var queue = [];
        var current = null;
        var line = null;
        var seen = null;
        var seenStage = null;
        var holdTimer = null;
        var fed = false;
        var played = false;
        var layer = null;
        var momentEl = null;
        var read = {};
        var native = Native.create(std);
        var wraps = [];
        var drawn = null;
        var screen = "";
        var own = {};
        var found = null;
        var empty = {};
        var gave = { at: 0, tried: 0, key: "" };

        // The room's race control panel and its chat stand where our banner does, and so do the game's pages. With the game's
        // screens hidden there is no banner either.
        function raceControlOpen() {
            var where = Place.view(std);
            return where === "page" || where === "hidden" || Place.chatOpen() || typeof document !== "undefined" && !!document.getElementsByClassName && document.getElementsByClassName(PANEL).length > 0;
        }

        function known() {
            var state = store.get();
            var told = (live(state) || {}).final;
            var from = std.race.carsFrom;
            return told && told.order ? withDrivers(state, from && from.stage === told.stage ? std.race.cars : []) : state;
        }

        function stageNow() {
            var from = std.race.carsFrom;
            return from ? from.stage : null;
        }

        function redraw() {
            wraps.forEach(function (w) { w.redraw(); });
            boards.slice().forEach(function (b) { b.setState({ turn: (b.state.turn || 0) + 1 }); });
        }

        function stageText(stage) {
            var loc = std.game.peek("common/core/Localisation");
            var key = "[WEEKEND_STAGE_" + stage + (std.race.session.weekendType === "rqf" && stage >= 5 && stage <= 7 ? "_RQF" : "") + "]";
            var text = loc && typeof loc.translate === "function" ? loc.translate(key) : null;
            return text && text !== key && text.charAt(0) !== "[" ? text : STAGES[stage];
        }

        function nextText(stage) {
            var next = nextStage(stage, std.game.data.get(["Weekend"], "weekendStageOrder", null), std.race.session.weekendType === "sprint");
            return next === null ? "Next: back to the team." : "Next: " + stageText(next) + ".";
        }

        // The host's result for the page that is open, as the game's rows are to show it. Every row asks at each of its draws.
        function shown() {
            var state = store.get();
            var now = Date.now();
            if (!on)
                return null;
            if (!found || found.state !== state || found.screen !== screen || now - found.at > Table.READ_MS) {
                var type = Table.typeAt(screen, std.game.data.get(["Weekend"], "currentStage", null));
                var player = type === null ? null : me(state);
                found = { state: state, screen: screen, at: now, is: player && !player.host ? hostResult(known(), type, mine(type), drawn.knows) : null };
            }
            return found.is;
        }

        // The game's table draws anew when its rows are in, after the driver beside it: that one draws again if it then differs.
        function anew() {
            var before = !!(found && found.is);
            found = null;
            own = {};
            if (!!shown() !== before)
                Promise.resolve().then(function () {
                    if (on)
                        drawn.handles.forEach(function (w) { w.redraw(); });
                });
        }

        function rowsOf(type) {
            try {
                return Table.read(std, type);
            }
            catch (e) {
                return [];
            }
        }

        function mine(type) {
            if (!own[type] || Date.now() - own[type].at > Table.READ_MS)
                own[type] = { at: Date.now(), rows: rowsOf(type) };
            return own[type].rows;
        }

        // A guest whose game ran no session of its own has a table of dashes and zeros. The words stand there alone until the
        // host's result is in, but not for ever: some rooms never send one.
        function coming(type, state, v) {
            var told = (live(state) || {}).final || {};
            var race = live(state).race;
            var idle = v !== "waiting" && v !== "paused" || (!(race && race.result) && told.state === "final" && told.stage === TABLES[type].stage);
            if (Table.typeAt(screen, std.game.data.get(["Weekend"], "currentStage", null)) !== type || idle || mine(type).some(function (r) { return above0(r.lap || r.q1 || r.q2 || r.q3) !== null; }))
                return false;
            if (!empty[type]) {
                var e = empty[type] = { over: false, timer: setTimeout(function () { e.over = true; redraw(); }, EMPTY_MS) };
            }
            return !empty[type].over;
        }

        function forgetEmpty() {
            Object.keys(empty).forEach(function (type) { clearTimeout(empty[type].timer); });
            empty = {};
        }

        // The host's page tells the room what it shows. A room that says something else by then, as after a restart, hears it
        // again.
        function give() {
            var now = Date.now();
            var state = store.get();
            var player = me(state);
            var race = (live(state) || {}).race;
            if (!player || !player.host || !race || !race.result || !act || typeof act.result !== "function" || now - gave.at < GIVE_MS)
                return;
            gave.at = now;
            var type = Table.typeAt(screen, std.game.data.get(["Weekend"], "currentStage", null));
            var rows = type === null ? [] : rowsOf(type);
            if (!rows.length)
                return;
            var body = Table.pack(type, rows);
            var key = JSON.stringify([body.stage, body.rows]);
            if (key === JSON.stringify([race.result.stage, race.result.rows]) || (key === gave.key && now - gave.tried < RETRY_MS))
                return;
            gave.key = key;
            gave.tried = now;
            act.result(body);
        }

        function noRows(game) {
            return Native.inside(game, "PostRaceTable_table", function (pane) { return Native.rebuild(pane, pane.attributes, []); });
        }

        class Board extends std.preact.Component {
            componentWillMount() {
                boards.push(this);
                this.broken = false;
            }

            componentWillReceiveProps(props) {
                if (props.items !== this.props.items || props.type !== this.props.type)
                    this.broken = false;
            }

            fail(e) {
                if (!this.broken)
                    std.log.error("room result: " + ((e && e.stack) || e));
                this.broken = true;
            }

            componentDidMount() {
                this.settle();
            }

            componentDidUpdate() {
                this.settle();
            }

            componentWillUnmount() {
                boards = boards.filter(function (b) { return b !== this; }, this);
                if (this.base)
                    Motion.stop(this.base);
            }

            settle() {
                var key = this.fresh;
                this.fresh = null;
                if (!key || counted[key])
                    return;
                counted[key] = true;
                (this.rows || []).forEach(function (r) {
                    if (r.total && r.points)
                        Motion.count(r.total, r.points, { from: 0, ms: COUNT_MS });
                });
            }

            render(props) {
                if (!on || this.broken)
                    return props.game;
                try {
                    return this.draw(props) || props.game;
                }
                catch (e) {
                    this.fail(e);
                        return props.game;
                }
            }

            // The game's own table stays as it is. Its free title row says when its order isn't final, or has the button to
            // the room's result where the screen has no tabs.
            draw(props) {
                var state = known();
                var table = TABLES[props.type];
                if (!table && ofHost(props.type))
                    return null;
                // The championship follows from the race: it is as right or wrong as that.
                var from = table || TABLES[0];
                var stage = from.stage;
                var host = table ? shown() : null;
                if (host && host.type === props.type)
                    return this.room(props, table, state, host.full ? carsOf(std, host.type, host.rows) : hostCars(state, stage, this.read(from)), "same", null, host.full);
                var v = verdict(state, stage, order);
                if (table && coming(props.type, state, v))
                    return Native.append(noRows(props.game), bar(h("div", { className: "f1m-finish-text" }, COMING)));
                var cars = this.read(from);
                var checked = check(state, stage, cars);
                var words = v !== "final" ? heldText(state, v) : CHECKED[checked];
                var said = words ? warn(words) : null;
                return (table && this.room(props, table, state, cars, checked, said, false)) || (said ? Native.append(props.game, bar(said)) : null);
            }

            // A table that can't be read must not take the words about the result with it.
            read(from) {
                try {
                    return readResult(std, from);
                }
                catch (e) {
                    if (!this.unread)
                        std.log.error("room result: " + ((e && e.stack) || e));
                    this.unread = true;
                    return [];
                }
            }

            room(props, table, state, cars, checked, said, full) {
                var stage = table.stage;
                if (!parts || !cars.length)
                    return null;
                var plain = !full && !me(state).host && !hostOrder(state, stage);
                var r = result(table.kind, plain ? placesOnly(cars) : checked === "differs" ? hostCars(state, stage, cars) : cars, state);
                if (!r.players.length)
                    return null;
                var button = tabbed && props.type === 0 ? null : h(parts.SimpleButton, {
                    rootClassName: "f1m-finish-button", label: Kit.model.gameText(opened[stage] ? "All cars" : plain ? "Room" : "Room result"), onSelect: function () { open(stage, !opened[stage]); }
                });
                if (!opened[stage])
                    return button || said ? Native.append(props.game, bar(said, button)) : null;
                var is = draws(h, parts, r, table.kind === "sprint-qualifying", plain);
                var rows = [];
                this.rows = rows;
                this.fresh = plain ? null : String(props.type);
                return h("div", { className: Kit.cls("PostRaceTable_root", props.rootClassName, props.modifiers) },
                    Native.find(props.game, "PostRaceTable_titleRace"),
                    h("div", { className: "PostRaceTable_titleMain" }, plain ? "Order in your game" : "Room result"),
                    Native.find(props.game, "PostRaceTable_headerRound"),
                    is.head(),
                    h("div", { className: "PostRaceTable_table f1m-finish-rows" },
                        r.players.map(function (p) {
                            var refs = { total: null, points: p.points };
                            rows.push(refs);
                            return is.player(p, refs);
                        }),
                        r.absent.map(is.absent),
                        r.level && r.players.length + r.absent.length < ROWS ? h("div", { key: "level", className: "f1m-finish-text f1m-finish-note" }, "Level on points: the better finish goes first.") : null),
                    bar(said || h("div", { className: "f1m-finish-text" }, [nextText(stage), lookingLine(state)].filter(Boolean).join("  ")), button));
            }
        }

        function warn(words) {
            return h("div", { className: "f1m-finish-text f1m-finish-warn" }, words);
        }

        function raceDiffers() {
            var stage = TABLES[0].stage;
            return !!hostOrder(known(), stage) && check(known(), stage, readResult(std, TABLES[0])) === "differs";
        }

        function bar(a, b) {
            return h("div", { key: "f1m-finish-bar", className: "f1m-finish-bar" }, a, b);
        }

        function open(stage, yes) {
            opened[stage] = yes;
            redraw();
        }

        // The race's results have the game's tabs: the room's result is one more. Its table belongs to the first tab, so the
        // driver and the fastest lap beside it stay the race's.
        function takesTabs(props) {
            var mine = on && /PostRaceSummaryView_tabBar/.test(String(props.rootClassName || "")) && Array.isArray(props.tabs);
            if (mine)
                tabbed = true;
            return !!mine && !!parts && !!me(known());
        }

        function addTab(props) {
            var stage = TABLES[0].stage;
            var last = props.tabs.length;
            var change = props.onChange;
            return Object.assign({}, props, {
                tabs: props.tabs.concat([h(parts.Tab, { rootClassName: "PostRaceSummaryView_tab f1m-finish-tab", label: Kit.model.gameText("Room"), focusOnHover: false, modifiers: "right", notificationIcon: !looked[stage] && !shown() && raceDiffers() })]),
                toggledIndex: opened[stage] && props.toggledIndex === 0 ? last : props.toggledIndex,
                onChange: function (i) {
                    opened[stage] = i === last;
                    looked[stage] = looked[stage] || i === last;
                    change(i === last ? 0 : i);
                    redraw();
                }
            });
        }

        // The host's championship for a guest's page, with this game's own, or null where the game's rows stay.
        function ofHost(type) {
            var own = me(store.get());
            if (!on || !own || own.host || !toldTable(store.get(), type).length)
                return null;
            // Every row of the table asks at each of its draws.
            if (!read[type] || Date.now() - read[type].at > Table.READ_MS)
                read[type] = { at: Date.now(), mine: championship(std, type) };
            var mine = read[type].mine;
            var rows = hostTable(store.get(), type, mine);
            return rows ? { rows: rows, mine: mine } : null;
        }

        // The row of the host's table that stands where this row of the game does.
        function hostRow(type, self) {
            var t = ofHost(type);
            var id = t ? num(std.game.data.get(self.props.context, STANDINGS[type].id, null)) : null;
            var at = id === null ? -1 : t.mine.map(function (r) { return r[0]; }).indexOf(id);
            return at >= 0 && String(t.rows[at]) !== String(t.mine[at]) ? t.rows[at] : null;
        }

        function wrapRows(type) {
            var s = STANDINGS[type];
            return native.wrap(s.module, s.name, {
                inner: true,
                when: function (_props, self) { return !!hostRow(type, self); },
                props: function (props, self) {
                    var id = hostRow(type, self)[0];
                    var driver = type === 1 ? std.race.driver(id) : null;
                    var team = type === 1 ? driver && driver.teamId : id;
                    var others = String(props.modifiers || "").split(" ").filter(function (m) { return m && m !== s.mine; });
                    return Object.assign(props, { modifiers: others.concat(team === me(store.get()).team ? [s.mine] : []).join(" ") });
                },
                state: function (state, self) {
                    var r = hostRow(type, self);
                    var out = Object.assign(state, { currentPoints: r[1], pointGain: r[2], positionChange: r[3] });
                    if (type === 2)
                        return Object.assign(out, { teamID: r[0] });
                    var driver = std.race.driver(r[0]);
                    return Object.assign(out, { driverFullName: std.game.data.get(["DriverData", String(r[0])], "driverFullName", "[DASH]"), teamID: driver ? driver.teamId : 0 });
                }
            });
        }

        // The table of the game's own practice, qualifying and race results. The overview before a session uses it too
        // (qualifyTitle): that one stays the game's.
        function takesTable(props) {
            if (!on || !me(known()) || /qualifyTitle/.test(String(props.modifiers || "")))
                return false;
            var type = props.tableType;
            return !!TABLES[type] || (CHAMPIONSHIP.indexOf(type) >= 0 && !me(known()).host);
        }

        function drawTable(vnode, c) {
            anew();
            return h(Board, { type: c.props.tableType, items: c.props.tableItems, rootClassName: c.props.rootClassName, modifiers: c.props.modifiers, game: drawn.table(vnode, c.props) });
        }

        class Moment extends std.preact.Component {
            componentDidMount() {
                momentEl = this.base;
                var m = this.props.moment;
                Motion.enter(this.base, "fade", { sound: false });
                if (m.me && Motion.sound)
                    Motion.sound("finish");
            }

            componentWillUnmount() {
                if (this.base)
                    Motion.stop(this.base);
            }

            render(props) {
                var m = props.moment;
                var c = Kit.teamColour(m.team);
                return h(Banner, { fill: c.fill, ink: c.ink, title: [m.name, m.place === null ? null : "P" + m.place].filter(Boolean).join("  "), text: ["Finished", m.driver, changeText(m.change)].filter(Boolean).join(", ") });
            }
        }

        // The game's race control banner, in a team's colour for a player and under the place where the game shows its own.
        function Banner(props) {
            var part = function (name) { return "RaceControlNotification_" + name + " accent show unroll"; };
            var fill = props.fill ? { backgroundColor: props.fill } : undefined;
            return h("div", { className: "f1m-finish-banner" },
                h("div", { className: part("root") },
                    h("div", { className: part("glassBorder") }),
                    h("div", { className: part("container") },
                        h("div", { className: part("right") },
                            h("div", { className: part("rightBackgroundColor") }),
                            h("div", { className: part("rightBackground") }),
                            h("div", { className: part("label") }, props.text)),
                        h("div", { className: part("left"), style: fill },
                            h("div", { className: part("leftBackground"), style: fill }),
                            h("div", { className: "RaceControlNotification_titleContainer f1m-finish-banner-title" },
                                h("div", { className: part("title"), style: props.ink ? { color: props.ink } : undefined }, props.title))))));
        }

        // One banner at a time: a car that crosses the line goes before the line about the final order.
        function Track(props) {
            return h("div", { className: "f1m-finish-track" },
                props.moment ? h(Moment, { key: props.moment.key, moment: props.moment })
                    : props.line ? h(Banner, { key: "line-" + props.line, title: "Result", text: props.line }) : null);
        }

        function show() {
            if (!layer && (current || line))
                layer = std.ui.mount("weekend", Track, { moment: current, line: line }, { live: false });
            else if (layer && !current && !line) {
                layer.remove();
                layer = null;
            } else if (layer)
                layer.update({ moment: current, line: line });
        }

        function skip() {
            if (current)
                advance();
        }

        function listen(yes) {
            if (typeof window === "undefined" || !window.addEventListener)
                return;
            ["keydown", "mousedown"].forEach(function (e) { window[yes ? "addEventListener" : "removeEventListener"](e, skip, true); });
        }

        function fadeOut() {
            var leaving = current;
            Motion.leave(momentEl, "fade").then(function () {
                if (on && leaving && current === leaving)
                    advance();
            });
        }

        function advance() {
            clearTimeout(holdTimer);
            holdTimer = null;
            var had = !!current;
            if (queue.length && (native.dialogOpen() || raceControlOpen()))
                queue = [];
            current = queue.shift() || null;
            if (current) {
                if (!had)
                    listen(true);
                holdTimer = setTimeout(fadeOut, queue.length ? MOMENT_SHORT_MS : MOMENT_MS);
            } else if (had)
                listen(false);
            show();
        }

        function clear() {
            queue = [];
            if (current)
                advance();
        }

        // A new session: what is known of the last one, or of the same stage a weekend ago, no longer counts.
        function forget() {
            counted = {};
            opened = {};
            looked = {};
            order = { final: null, missing: null, quiet: order.quiet };
        }

        function look() {
            var session = std.race.session;
            var stage = session.inSession ? session.stage : null;
            if (stage !== seenStage) {
                seenStage = stage;
                seen = null;
                clear();
                if (stage !== null) {
                    taking = false;
                    order.career = false;
                    if (played)
                        forget();
                    played = true;
                }
            }
            if (current && raceControlOpen())
                clear();
            var over = OVER.indexOf(session.state) >= 0;
            if (stage !== null && RACES.indexOf(session.kind) >= 0 && (over || !seen)) {
                var cars = std.race.cars;
                if (cars.length) {
                    var c = crossings(seen, cars, known(), over);
                    seen = c.seen;
                    if (c.fresh.length) {
                        queue = enqueue(queue, c.fresh);
                        if (!current)
                            advance();
                    }
                }
            }
            career();
            give();
            var next = raceControlOpen() ? null : cinema ? cinemaLine() : over ? trackLine(known(), session, stage, order) : null;
            if (next !== line) {
                line = next;
                show();
            }
        }

        // After a session this game takes the host's career. Once that is through, what the host has is what this game has.
        // The room says "importing" meanwhile (older ones only in words); anything but a clean end leaves the mark.
        function career() {
            var l = live(store.get());
            if (!l)
                return;
            if (l.not_live_kind === "importing" || /taking the host's career/.test(String(l.not_live || "")))
                taking = !std.race.session.inSession;
            else if (taking) {
                taking = false;
                if (!l.not_live && !l.host_left && !l.blocked && !l.paused) {
                    order = Object.assign({}, order, { career: true });
                    redraw();
                }
            }
        }

        // The game's films after the race show its winner: the guest is told there too.
        function cinemaLine() {
            var state = known();
            var own = me(state);
            if (!own || own.host)
                return null;
            var now = stageNow();
            var v = verdict(state, now === null ? TABLES[0].stage : now, order);
            return v !== "final" ? shortText(state, v) : raceDiffers() ? CHECKED.differs : null;
        }

        function feed(data) {
            if (!on || !data)
                return;
            fed = true;
            order = follow(order, data, stageNow());
            redraw();
        }

        if (std.screen.view === "RaceWeekend") {
            var table = native.wrap(TABLE, "PostRaceTable", { when: takesTable, render: drawTable });
            drawn = Table.wrap(std, native, shown, function (team) { return team === (me(store.get()) || {}).team; });
            wraps = [table, native.wrap(TABS, "TabBarWithInputIcons", { inner: true, when: takesTabs, props: addTab })].concat(drawn.handles, CHAMPIONSHIP.map(wrapRows));
            Promise.all(Object.keys(PARTS).map(function (name) {
                return std.game.require(PARTS[name]).then(function (m) { return [name, m && m[name]]; });
            })).then(function (all) {
                var found = {};
                all.forEach(function (x) { found[x[0]] = x[1]; });
                if (!on)
                    return;
                if (all.some(function (x) { return typeof x[1] !== "function"; }))
                    throw new Error("a part of the game's results table is missing");
                parts = found;
                redraw();
            }).then(null, function (e) { std.log.error("room result: " + ((e && e.stack) || e)); });
            if (native.watchScreen)
                native.watchScreen(function (now) {
                    cinema = FILMS.indexOf(now.name) >= 0;
                    screen = now.name;
                    forgetEmpty();
                    if (Table.SCREENS.indexOf(screen) >= 0)
                        redraw();
                });
            var poll = std.events.on("poll", look);
            undo.push(function () { poll.remove(); });
            undo.push(store.watch(function (s) {
                var l = live(s) || {};
                return { members: l.members, gate: l.race && l.race.gate, result: l.race && l.race.result, tables: l.race && l.race.together && l.race.together.tables, looking: l.looking, final: l.final, left: l.host_left, says: l.not_live, kind: l.not_live_kind, blocked: l.blocked, paused: l.paused };
            }, function () { career(); redraw(); }));
            if (std.native && std.native.on) {
                var heard = std.native.on(FEED, feed);
                undo.push(function () { heard.remove(); });
                // The feed only speaks when it changes: ask once for a view that opened after it did.
                std.native.call("race.puppet", "feed", null).then(function (r) {
                    if (!fed && r && r.status === "ok")
                        feed(r.result);
                }, function () { return null; });
            }
        }

        return function () {
            on = false;
            wraps = [];
            forgetEmpty();
            undo.forEach(function (f) { f(); });
            native.remove();
            clear();
            clearTimeout(holdTimer);
            line = null;
            show();
            redraw();
            boards = [];
            release();
        };
    }

    return {
        id: "finish",
        model: {
            lapText: lapText, placed: placed, result: result, verdict: verdict, follow: follow, withDrivers: withDrivers, check: check, heldText: heldText, trackLine: trackLine,
            crossings: crossings, enqueue: enqueue, changeText: changeText, nextStage: nextStage, lookingLine: lookingLine, readResult: readResult, hostResult: hostResult, carsOf: carsOf, championship: championship, hostTable: hostTable
        },
        mount: mount
    };
});
