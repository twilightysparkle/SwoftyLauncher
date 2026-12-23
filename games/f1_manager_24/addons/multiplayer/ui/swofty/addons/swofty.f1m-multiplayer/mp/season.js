// The season as a contest between the room's players: names in the game's own standings and one more tab in its standings
// screen, which opens by itself once after the last race. Every figure comes from the career on this PC.
define(["./kit", "./native"], function (Kit, Native) {
    "use strict";

    var F1 = "1";
    var STANDING = ["pos", "points", "thisSeasonWins", "thisSeasonPolePositions"];
    var RESULT = ["teamID", "finishPos", "pointsGained", "DNF"];
    var SETTLE_MS = 60;
    var DIALOG_MS = 3000;
    var DIALOG_TRIES = 40;
    // The game's picture area in the side panel is 55.5 x 27.8 vh.
    var CHART_W = 50;
    var CHART_H = 18;
    var ALL_NAMES = 7;
    var CHART_NAMES = 20;
    var CHART_NAMES_SMALL = 13;
    var CHART_SMALL = 60;
    var NAME_GAP = 2.6;
    var SEEN = "swofty.f1m.mp.season.seen";
    var CELLS = "project/components/dataTable/";
    var RACE_ROWS = "project/modules/raceWeekend/dataView/standings/";
    var DASHBOARD = "project/components/Standings";
    var STANDINGS = "project/modules/standings/TeamManagementStandings";
    var NAVIGATION = "project/utils/TeamManagementNavigation";
    var SCREENS = "project/data/TeamScreens";
    // The game's own parts the tab is made of. One missing in another game version: no tab.
    var PARTS = {
        Tab: "common/components/Tab",
        DSCollectionTable: "project/components/dataTable/DSCollectionTable",
        DSCollectionTableCell: "project/components/dataTable/DSCollectionTableCell",
        DSCollectionTableCellTeam: "project/components/dataTable/DSCollectionTableCellTeam",
        DSCollectionTableCellPositionDelta: "project/components/dataTable/DSCollectionTableCellPositionDelta",
        DSCollectionTableCellIntDelta: "project/components/dataTable/DSCollectionTableCellIntDelta",
        TeamManagementStandingsTeam: "project/modules/standings/TeamManagementStandingsTeam",
        InfoPanel: "project/components/InfoPanel",
        InfoPanelSubTitle: "project/components/InfoPanelSubTitle",
        IconLabel: "project/components/IconLabel"
    };
    var TAB = 3;
    var ROWS = {
        Points: { icon: "pointsScheme" },
        "Races ahead": { icon: "doubleFlags" },
        "Best result": { icon: "podium" },
        Wins: { icon: "trophy", label: "[WINS]" },
        Poles: { icon: "polePosition", label: "[POLE_POSITIONS]" },
        Retirements: { icon: "warningDiamondSimple" }
    };

    function number(v) {
        return typeof v === "number" && isFinite(v) ? v : null;
    }

    function digits(keys) {
        return (Array.isArray(keys) ? keys : []).map(String).filter(function (k) { return /^\d+$/.test(k); });
    }

    function join(names) {
        return names.length < 3 ? names.join(" and ") : names.slice(0, -1).join(", ") + " and " + names[names.length - 1];
    }

    function points(n) {
        return n === null || n === undefined ? "-" : String(Math.round(n * 100) / 100);
    }

    function ordinal(n) {
        var ten = n % 100;
        var end = ten > 10 && ten < 14 ? "th" : ["th", "st", "nd", "rd"][n % 10] || "th";
        return n + end;
    }

    // One entry per team that a player runs. Two players on one team share its line.
    function players(state) {
        var live = state && state.room && state.live;
        var names = (state && state.room && state.room.team_names) || {};
        var byTeam = {};
        var out = [];
        ((live && live.members) || []).forEach(function (m) {
            if (!m || typeof m.team !== "number" || m.team < 1 || m.spectator)
                return;
            var p = byTeam[m.team];
            if (!p) {
                p = byTeam[m.team] = { team: m.team, names: [], me: false, away: true, teamName: names[m.team] || null };
                out.push(p);
            }
            p.names.push(String(m.name || "").replace(/[[\]]/g, "") || "Player");
            p.me = p.me || m.id === live.me;
            p.away = p.away && m.connected === false;
        });
        return out.map(function (p) {
            return { team: p.team, name: join(p.names), me: p.me, away: p.away, teamName: p.teamName };
        });
    }

    // rows: what each driver did in one race, sprint: the same for its sprint, or an empty list.
    function raceTeams(rows, sprint) {
        var out = {};
        var of = function (team) {
            return out[team] || (out[team] = { race: 0, sprint: 0, best: null, dnf: 0 });
        };
        rows.forEach(function (r) {
            if (number(r.teamID) === null)
                return;
            var t = of(r.teamID);
            t.race += number(r.pointsGained) || 0;
            if (r.DNF)
                t.dnf += 1;
            else if (r.finishPos > 0 && (t.best === null || r.finishPos < t.best))
                t.best = r.finishPos;
        });
        sprint.forEach(function (r) {
            if (number(r.teamID) !== null)
                of(r.teamID).sprint += number(r.pointsGained) || 0;
        });
        return out;
    }

    // The race rows may or may not hold the sprint's points already: the official totals say which.
    function sprintIsApart(races, standings) {
        var off = [0, 0];
        Object.keys(standings).forEach(function (team) {
            var official = number(standings[team].points);
            if (official === null)
                return;
            var race = 0;
            var sprint = 0;
            races.forEach(function (r) {
                var t = r.teams[team];
                race += t ? t.race : 0;
                sprint += t ? t.sprint : 0;
            });
            off[0] += Math.abs(official - race - sprint);
            off[1] += Math.abs(official - race);
        });
        return off[0] <= off[1];
    }

    function summary(raw, list) {
        var races = raw.races || [];
        var standings = raw.standings || {};
        var apart = sprintIsApart(races, standings);
        var out = list.map(function (p) {
            var s = standings[p.team] || {};
            var line = [0];
            var finishes = [];
            var best = null;
            var wins = 0;
            var dnf = 0;
            races.forEach(function (r) {
                var t = r.teams[p.team] || { race: 0, sprint: 0, best: null, dnf: 0 };
                line.push(line[line.length - 1] + t.race + (apart ? t.sprint : 0));
                finishes.push(t.best);
                if (t.best !== null && (best === null || t.best < best))
                    best = t.best;
                wins += t.best === 1 ? 1 : 0;
                dnf += t.dnf;
            });
            return {
                team: p.team, name: p.name, me: p.me, away: p.away,
                teamName: p.teamName || (raw.names && raw.names[p.team]) || "Team " + p.team,
                pos: s.pos > 0 ? s.pos : null,
                points: number(s.points) === null ? line[line.length - 1] : s.points,
                wins: number(s.thisSeasonWins) === null ? wins : s.thisSeasonWins,
                poles: number(s.thisSeasonPolePositions),
                best: best, dnf: dnf, line: line, finishes: finishes
            };
        });
        out.sort(function (a, b) {
            if (a.pos !== null && b.pos !== null && a.pos !== b.pos)
                return a.pos - b.pos;
            return b.points - a.points || (a.name < b.name ? -1 : a.name > b.name ? 1 : 0);
        });
        out.forEach(function (p, i) { p.gap = i ? out[i - 1].points - p.points : null; });
        return {
            season: raw.season, finished: races.length, total: Math.max(raw.total || 0, races.length), over: !!raw.over,
            track: races.length ? races[races.length - 1].track : null, players: out
        };
    }

    // To the player in the row above, whose name stands there.
    function gapText(list, i) {
        if (list.length < 2)
            return "";
        var gap = i ? list[i].gap : list[1].gap;
        if (!(gap > 0))
            return "Level";
        return points(gap) + (i ? " behind" : " ahead");
    }

    function progressText(s) {
        if (!s.finished)
            return "No race finished yet";
        if (s.over)
            return "All " + s.finished + " races finished";
        return "After race " + s.finished + (s.total > s.finished ? " of " + s.total : "");
    }

    function lead(a, b, low) {
        if (a === b || a === null && b === null)
            return null;
        if (a === null || b === null)
            return a === null ? "b" : "a";
        return (low ? a < b : a > b) ? "a" : "b";
    }

    function compare(a, b) {
        var ahead = [0, 0];
        a.finishes.forEach(function (x, i) {
            var who = lead(x, b.finishes[i], true);
            if (who)
                ahead[who === "a" ? 0 : 1] += 1;
        });
        var place = function (n) { return n === null ? "-" : "P" + n; };
        return [
            { label: "Points", a: points(a.points), b: points(b.points), better: lead(a.points, b.points) },
            { label: "Races ahead", a: String(ahead[0]), b: String(ahead[1]), better: lead(ahead[0], ahead[1]) },
            { label: "Best result", a: place(a.best), b: place(b.best), better: lead(a.best, b.best, true) },
            { label: "Wins", a: points(a.wins), b: points(b.wins), better: lead(a.wins, b.wins) },
            { label: "Poles", a: points(a.poles), b: points(b.poles), better: a.poles === null || b.poles === null ? null : lead(a.poles, b.poles) },
            { label: "Retirements", a: points(a.dnf), b: points(b.dnf), better: lead(a.dnf, b.dnf, true) }
        ];
    }

    // The pair to compare: the player here (or the first one), and the chosen team or the closest player.
    function pair(list, team) {
        if (list.length < 2)
            return null;
        var at = list.map(function (p) { return p.me; }).indexOf(true);
        if (at < 0)
            at = 0;
        var other = list.filter(function (p, i) { return i !== at && p.team === team; })[0];
        return [list[at], other || list[at ? at - 1 : 1]];
    }

    function step(max) {
        var rough = max / 4;
        var ten = Math.pow(10, Math.floor(Math.log(rough) / Math.LN10));
        var over = [1, 2, 5, 10].filter(function (n) { return n * ten >= rough; })[0] || 10;
        return Math.max(1, over * ten);
    }

    // Names at the line ends, pushed apart so that none covers another and all stay inside the height.
    function spread(tops, gap, height) {
        var order = tops.map(function (y, i) { return { y: y, i: i }; }).sort(function (a, b) { return a.y - b.y || a.i - b.i; });
        order.forEach(function (o, n) {
            o.y = Math.max(o.y, n ? order[n - 1].y + gap : 0);
        });
        for (var n = order.length - 1; n >= 0; n--)
            order[n].y = Math.min(order[n].y, n === order.length - 1 ? height : order[n + 1].y - gap);
        var out = [];
        order.forEach(function (o) { out[o.i] = o.y; });
        return out;
    }

    // Everything in vh, measured from the top left. A line is a row of straight pieces, each a turned thin box.
    function chart(s, width, height, shown) {
        var small = width < CHART_SMALL;
        // The names stand at the last race, so early in a season the races can use nearly the full width.
        var plot = Math.min(width - 1, (width - (small ? CHART_NAMES_SMALL : CHART_NAMES)) * Math.max(1, s.total) / Math.max(1, s.finished));
        var most = 1;
        s.players.forEach(function (p) { p.line.forEach(function (v) { most = Math.max(most, v); }); });
        var every = step(most);
        var top = Math.ceil(most / every) * every;
        var wide = plot / Math.max(1, s.total);
        var y = function (v) { return height - Math.max(0, v) / top * height; };
        var levels = [];
        for (var v = 0; v <= top; v += every)
            levels.push({ value: v, y: y(v) });
        var skip = Math.max(1, Math.ceil(s.total / (small ? 8 : 12)));
        var rounds = [];
        for (var r = 1; r <= s.total; r++)
            if (r % skip === 0)
                rounds.push({ round: r, x: r * wide, done: r <= s.finished });
        var lines = s.players.map(function (p) {
            var pieces = [];
            for (var i = 1; i < p.line.length; i++) {
                var dy = y(p.line[i]) - y(p.line[i - 1]);
                pieces.push({ x: (i - 1) * wide, y: y(p.line[i - 1]), length: Math.sqrt(wide * wide + dy * dy), angle: Math.atan2(dy, wide) * 180 / Math.PI });
            }
            return { team: p.team, name: p.name, me: p.me, pieces: pieces, x: s.finished * wide, y: y(p.line[p.line.length - 1]) };
        });
        var named = lines.filter(function (l) { return !shown || shown(l); });
        var names = spread(named.map(function (l) { return l.y; }), Math.min(NAME_GAP, (height - 0.8) / Math.max(1, named.length - 1)), height - 0.8);
        named.forEach(function (l, i) { l.nameY = names[i]; });
        return { width: width, height: height, plot: plot, levels: levels, rounds: rounds, lines: lines };
    }

    // The grey second line of the panel's heading.
    function heading(s) {
        if (!s || !s.finished || !s.players.length)
            return "Multiplayer Career";
        return s.over && s.players.length > 1 ? s.players[0].name + " wins the season" : progressText(s);
    }

    function isF1Standings(context) {
        var c = Array.isArray(context) ? context.map(String) : [];
        return c[0] === "SeasonStandings" ? c[2] === F1 : c[0] === "Races" && c[2] === "SeasonalStandings" && c[4] === F1;
    }

    // Reads the season while someone looks at it. Finished races are kept, so a new race reads one race.
    function createReader(std, store) {
        var data = std.game.data;
        var users = [];
        var handles = [];
        var inner = [];
        var innerKey = null;
        var races = null;
        var teams = null;
        var drivers = null;
        var season = null;
        var kept = {};
        var keptFor = null;
        var timer = null;
        var last = null;

        function clear(list) {
            list.splice(0).forEach(function (r) {
                if (typeof r === "function")
                    r();
                else if (r && r.remove)
                    r.remove();
            });
        }

        function later(fn, ms) {
            clearTimeout(timer);
            timer = setTimeout(function () {
                timer = null;
                try {
                    fn();
                }
                catch (e) {
                    std.log.error("season: reading the standings failed: " + ((e && e.message) || e));
                }
            }, ms);
        }

        function soon() {
            if (users.length)
                later(begin, SETTLE_MS);
        }

        function rowsOf(context) {
            return drivers.map(function (id) { return data.getMany(context.concat(id), RESULT); })
                .filter(function (r) { return number(r.teamID) !== null; });
        }

        function follow(list) {
            var key = season + ":" + list.map(function (p) { return p.team; }).join(",");
            if (key === innerKey)
                return;
            clear(inner);
            if (!innerKey || innerKey.split(":")[0] !== String(season)) {
                teams = drivers = null;
            }
            innerKey = key;
            var base = ["SeasonStandings", String(season), F1];
            inner.push(data.watchChildren(base.concat("Teams"), function (keys) { teams = digits(keys); soon(); }));
            inner.push(data.watchChildren(base.concat("Drivers"), function (keys) { drivers = digits(keys); soon(); }));
            list.forEach(function (p) {
                inner.push(data.watch(base.concat("Teams", String(p.team)), "points", soon, { immediate: false }));
            });
        }

        function begin() {
            var state = store.get();
            var list = players(state);
            season = number(data.get(["SeasonStandings"], "currentSeasonID", null));
            if (season === null || !races)
                return;
            follow(list);
            if (!teams || !drivers)
                return;
            var room = (state.room && state.room.code) + ":" + season;
            if (keptFor !== room) {
                kept = {};
                keptFor = room;
            }
            var calendar = races.filter(function (id) { return data.get(["Races", id], "isF1Race", false); }).map(function (id) {
                var at = ["Races", id];
                return {
                    id: id, at: at.concat("SeasonalStandings", String(season), F1), day: number(data.get(at, "day", null)) || 0,
                    track: number(data.get(at, "trackID", null)), winner: number(data.get(at.concat("SeasonalStandings", String(season), F1), "winner", null))
                };
            }).sort(function (a, b) { return a.day - b.day || Number(a.id) - Number(b.id); });
            var done = calendar.filter(function (r) { return r.winner !== null && r.winner >= 0; });
            read(list, calendar, done, 0);
        }

        // One race for each turn of the timer, so that a long season never holds a frame. The last one is always read
        // again: its result can still change.
        function read(list, calendar, done, i) {
            while (i < done.length - 1 && kept[done[i].id] && kept[done[i].id].winner === done[i].winner)
                i += 1;
            if (i >= done.length)
                return finish(list, calendar, done);
            var r = done[i];
            var sprint = data.get(r.at.concat("Sprint"), "day", 0) > 0 ? rowsOf(r.at.concat("Sprint")) : [];
            var rows = rowsOf(r.at.concat("Race"));
            kept[r.id] = { winner: r.winner, track: r.track, any: rows.length > 0, teams: raceTeams(rows, sprint) };
            later(function () { read(list, calendar, done, i + 1); }, 0);
        }

        function finish(list, calendar, done) {
            var standings = {};
            var names = {};
            teams.forEach(function (id) {
                standings[id] = data.getMany(["SeasonStandings", String(season), F1, "Teams", id], STANDING);
            });
            list.forEach(function (p) { names[p.team] = data.get(["Teams", "TeamsList", String(p.team)], "teamName", null); });
            var next = data.get(["Races"], "nextRaceID", null);
            last = summary({
                season: season, total: calendar.length, standings: standings, names: names,
                over: done.length > 0 && (next === -1 || done.length === calendar.length),
                races: done.map(function (r) { return kept[r.id]; }).filter(function (r) { return r.any; })
            }, list);
            users.slice().forEach(function (fn) { fn(last); });
        }

        function start() {
            ["prevRaceID", "nextRaceID"].forEach(function (p) { handles.push(data.watch(["Races"], p, soon, { immediate: false })); });
            handles.push(data.watch(["SeasonStandings"], "currentSeasonID", soon, { immediate: false }));
            handles.push(data.watchChildren(["Races"], function (keys) { races = digits(keys); soon(); }));
            handles.push(store.watch(players, soon));
            soon();
        }

        function stop() {
            clearTimeout(timer);
            timer = null;
            clear(handles);
            clear(inner);
            innerKey = races = teams = drivers = last = null;
        }

        return {
            open: function (fn) {
                var on = true;
                users.push(fn);
                if (users.length === 1)
                    start();
                else if (last)
                    fn(last);
                return function () {
                    if (!on)
                        return;
                    on = false;
                    users.splice(users.indexOf(fn), 1);
                    if (!users.length)
                        stop();
                };
            },
            stop: function () {
                users = [];
                stop();
            }
        };
    }

    // The game draws its rows as always; the player's name is added to what it drew.
    function createMarks(std, store) {
        var learnt = {};
        var wraps = [];
        var owners = {};
        // The rows of the hub's small table are private classes. The component around each one gives it away when it draws.
        var native = Native.create({
            log: std.log, h: std.h, screen: std.screen,
            game: { require: function (id) { return learnt[id] ? Promise.resolve(learnt[id]) : std.game.require(id); } }
        });

        function wrap(id, name, spec) {
            wraps.push(native.wrap(id, name, spec));
        }

        function learn(name, vnode, spec) {
            if (!vnode || typeof vnode.nodeName !== "function" || learnt[name])
                return;
            learnt[name] = {};
            learnt[name][name] = vnode.nodeName;
            wrap(name, name, spec);
        }

        function withProp(vnode, prop) {
            var hit = null;
            var look = function (v, depth) {
                if (hit || !v || typeof v !== "object" || depth > 8)
                    return;
                if (typeof v.nodeName === "function" && v.attributes && v.attributes[prop] !== undefined)
                    hit = v;
                else
                    (v.children || []).forEach(function (c) { look(c, depth + 1); });
            };
            look(vnode, 0);
            return hit;
        }

        function name(team, focused) {
            var p = owners[team];
            return Kit.h("div", {
                key: "mp-season-owner",
                className: Kit.cls("mp-season-owner", focused && "mp-season-owner-focused", p.away && "mp-season-owner-away"),
                style: focused ? {} : { color: Kit.teamColour(team).text }
            }, p.me ? "You" : p.name);
        }

        function raceRow(id, part) {
            wrap(id, part, {
                inner: true,
                when: function (props) { return !!props.item && !!owners[props.item.teamID]; },
                render: function (vnode, at) {
                    return Native.inside(vnode, "constructors", function (v) { return Native.append(v, name(at.props.item.teamID, at.props.focused)); });
                }
            });
        }

        function own(list) {
            owners = {};
            list.forEach(function (p) { owners[p.team] = p; });
        }

        own(players(store.get()));
        if (std.screen.view === "RaceWeekend") {
            raceRow(RACE_ROWS + "DataViewStandingsDriversRow", "DataViewStandingsDriversRow");
            raceRow(RACE_ROWS + "DataViewStandingsConstructorsRow", "DataViewStandingsConstructorsRow");
        }
        else if (std.screen.view === "TeamManagement") {
            wrap(CELLS + "DSCollectionTableCellTeam", "DSCollectionTableCellTeam", {
                when: function (props) { return isF1Standings(props.context); },
                render: function (vnode, at) {
                    // The team it drew: a driver with two contracts is shown at another team than the table's value.
                    var drawn = withProp(vnode, "teamID");
                    var team = drawn && drawn.attributes.teamID;
                    return owners[team] ? Native.append(vnode, name(team, / focused /.test(" " + (at.props.modifiers || "") + " "))) : vnode;
                }
            });
            wrap(CELLS + "DSCollectionTableCellDriverLink", "DSCollectionTableCellDriverName", {
                when: function (props, self) { return !!(self.state && owners[self.state.teamID]) && isF1Standings(props.context); },
                render: function (vnode) { return Native.addClass(vnode, "mp-season-driver"); }
            });
            wrap(DASHBOARD, "Standings", {
                inner: true,
                render: function (vnode) {
                    learn("StandingsContent", withProp(vnode, "sortedTeams"), {
                        render: function (content) {
                            learn("StandingsRow", withProp(content, "points"), {
                                when: function (props) { return !!owners[props.teamID]; },
                                render: function (row, at) {
                                    return Native.inside(row, "StandingsRow_leftSideBox", function (v) { return Native.append(v, name(at.props.teamID, false)); });
                                }
                            });
                            return content;
                        }
                    });
                    return vnode;
                }
            });
        }
        var unwatch = store.watch(players, function (list) {
            own(list);
            wraps.forEach(function (w) { w.redraw(); });
        });

        return {
            native: native,
            remove: function () {
                unwatch();
                native.remove();
            }
        };
    }

    function Chart(props) {
        var h = Kit.h;
        var bright = props.pair ? [props.pair[0].team, props.pair[1].team] : null;
        var all = !bright || props.season.players.length <= ALL_NAMES;
        var c = chart(props.season, props.width, props.height, function (l) { return all || l.me || bright.indexOf(l.team) >= 0; });
        return h("div", { className: "mp-season-chart", style: { width: c.width + "vh", height: c.height + 3 + "vh" } },
            c.levels.map(function (l) {
                return h("div", { key: "l" + l.value, className: "mp-season-level", style: { top: l.y + "vh", width: c.plot + "vh" } },
                    l.value ? h("div", { className: "mp-season-value" }, points(l.value)) : null);
            }),
            c.rounds.map(function (r) {
                return h("div", { key: "r" + r.round, className: Kit.cls("mp-season-round", !r.done && "mp-season-ahead"), style: { left: r.x - 2 + "vh", top: c.height + 0.6 + "vh" } }, String(r.round));
            }),
            c.lines.map(function (l) {
                var thick = l.me ? 0.5 : 0.3;
                var fill = Kit.teamVar(l.team);
                return h("div", { key: "t" + l.team, className: "mp-season-line" },
                    h("div", { className: Kit.cls("mp-season-line", bright && bright.indexOf(l.team) < 0 && "mp-season-back") }, l.pieces.map(function (p, i) {
                        return h("div", { key: i, className: "mp-season-piece", style: { left: p.x + "vh", top: p.y - thick / 2 + "vh", width: p.length + thick / 2 + "vh", height: thick + "vh", backgroundColor: fill, transform: "rotate(" + p.angle.toFixed(3) + "deg)" } });
                    }), h("div", { className: "mp-season-end", style: { left: l.x - 0.45 + "vh", top: l.y - 0.45 + "vh", backgroundColor: fill } })),
                    l.nameY === undefined ? null : h("div", { className: Kit.cls("mp-season-name", l.me && "mp-season-name-me"), style: { left: l.x + 1.2 + "vh", top: l.nameY - 1.2 + "vh", maxWidth: c.width - l.x - 1.2 + "vh", color: Kit.teamColour(l.team).text } }, l.me ? "You" : l.name));
            }));
    }

    // The tree with fn applied to every element the test picks. The game keeps vnodes, so they are copied, never changed.
    function change(vnode, test, fn) {
        if (!vnode || typeof vnode !== "object" || vnode.nodeName === undefined)
            return vnode;
        var out = test(vnode) ? fn(vnode) : vnode;
        if (out !== vnode)
            return out;
        var list = Array.prototype.slice.call(vnode.children || []);
        var other = false;
        list.forEach(function (c, i) {
            list[i] = change(c, test, fn);
            other = other || list[i] !== c;
        });
        return other ? Object.assign({}, vnode, { children: list }) : vnode;
    }

    function withProps(vnode, props) {
        return Object.assign({}, vnode, { attributes: Object.assign({}, vnode.attributes, props) });
    }

    // One more tab in the game's standings screen: its own table with only the players' teams, and its side panel with
    // the season's lines and two players side by side.
    function createTab(std, store, reader, native) {
        var h = Kit.h;
        var game = null;
        var wrapped = null;
        var opened = [];
        var stopped = false;
        var list = players(store.get());

        class Reading extends std.preact.Component {
            constructor(props) {
                super(props);
                this.state = { season: null };
            }

            componentDidMount() {
                var self = this;
                self.close = reader.open(function (season) { self.setState({ season: season }); });
            }

            componentWillUnmount() {
                if (this.close)
                    this.close();
            }
        }

        class Heading extends Reading {
            render(_props, state) {
                return h("div", { className: "mp-season-heading" }, heading(state.season));
            }
        }

        class GapCell extends Reading {
            render(props, state) {
                var s = state.season;
                var i = s ? s.players.map(function (p) { return p.team; }).indexOf(props.value) : -1;
                return h("div", { className: Kit.cls("DSCollectionTable_cell mp-season-gap", props.modifiers) }, i >= 0 && s.finished ? gapText(s.players, i) || "-" : "-");
            }
        }

        class Side extends Reading {
            render(props, state) {
                var s = state.season;
                var two = s && s.finished ? pair(s.players, props.team) : null;
                if (!two)
                    return h(game.TeamManagementStandingsTeam, { context: props.context });
                return h(game.InfoPanel, { rootClassName: "TeamManagementStandingsTeam_root width-600" },
                    h("div", { className: "TeamManagementStandingsTeam_logoTile" },
                        h("div", { className: "TeamManagementStandingsTeam_outline" }),
                        h("div", { className: "mp-season-lines" }, h(Chart, { season: s, pair: s.players.length > 2 ? two : null, width: CHART_W, height: CHART_H }))),
                    h("div", { className: "TeamManagementStandingsTeam_iconLabels" },
                        h(game.InfoPanelSubTitle, { rootClassName: "mp-season-pair", label: Kit.model.gameText(two.map(function (p) { return p.me ? "You" : p.name; }).join(" / ")), modifiers: "unfocusablePanel noTopMargin" }),
                        compare(two[0], two[1]).map(function (f) {
                            return h(game.IconLabel, {
                                key: f.label, rootClassName: "TeamManagementStandingsTeam_iconLabel", modifiers: "iconWhite titleFontValue smallIcon24",
                                label: ROWS[f.label].label || Kit.model.gameText(f.label), icon: "img/icons/" + ROWS[f.label].icon + ".svg",
                                value: Kit.model.gameText(f.a + " / " + f.b)
                            });
                        })));
            }
        }

        function table(self) {
            var teams = list.map(function (p) { return p.team; });
            return h(game.DSCollectionTable, {
                key: "mp-season-" + teams.join("-"), rootClassName: "TeamManagementStandings_table", modifiers: Kit.cls(self.props.modifiers, "indentedRows"),
                collectionContext: ["SeasonStandings", String(self._currentSeason), F1, "Teams"],
                filterFunction: function (context) { return teams.indexOf(Number(context[context.length - 1])) >= 0; },
                rowModifierFunction: self.playerTeamRowModifier, headerModifier: "noScrollBar", rowType: 1, onFocusRow: self.onFocusRow,
                scrollPaneProps: { focusable: true, rootClassName: "TeamManagementStandings_scrollPane" },
                sortPropName: "pos", sortFunction: self.sortByPos, onRowsUpdated: self.onTableRowsUpdated,
                columnsData: [
                    { headerLabel: "[POS]", propName: "pos", modifiers: "constructorStandings pos", extraProp: "posChangeLastRace", formatter: self.intFormatter, cellConstructor: game.DSCollectionTableCellPositionDelta },
                    { headerLabel: "[CONSTRUCTOR_SINGULAR]", propName: "teamID", modifiers: "lighterBackground constructorStandings constructor", cellConstructor: game.DSCollectionTableCellTeam },
                    { headerLabel: "[WINS]", propName: "thisSeasonWins", modifiers: "width1", formatter: self.intFormatter, cellConstructor: game.DSCollectionTableCell },
                    { headerLabel: Kit.model.gameText("Interval"), propName: "teamID", modifiers: "lighterBackground width2", cellConstructor: GapCell },
                    { headerLabel: "[POINTS]", headerModifier: "endRow", propName: "points", modifiers: "constructorStandings points", extraProp: "pointsChangeLastRace", formatter: self.intFormatter, cellConstructor: game.DSCollectionTableCellIntDelta }
                ]
            });
        }

        function draw(vnode, at) {
            var self = at.self;
            if (opened.indexOf(self) < 0)
                opened = opened.filter(function (c) { return c.base; }).concat([self]);
            var out = change(vnode, function (v) { return Native.hasClass(v, "TeamManagementStandings_tabBar"); }, function (v) {
                return withProps(v, { tabs: v.attributes.tabs.slice(0, TAB).concat([h(game.Tab, { label: Kit.model.gameText("Players") })]) });
            });
            if (at.state.toggledIndex !== TAB)
                return out;
            var context = at.state.context;
            // F2 and F3 have no players: closed here, as the game does it for its pit stop tab.
            out = change(out, function (v) { return !!v.attributes && v.attributes.currentSelectedFormula !== undefined; }, function (v) {
                return withProps(v, { disabledF2: true, disabledF3: true });
            });
            out = Native.inside(out, "TeamManagementStandings_headerBottom", function (v) { return Object.assign({}, v, { children: [h(Heading, { key: "mp-season-heading" })] }); });
            out = Native.inside(out, "TeamManagementStandings_table", function () { return table(self); });
            return Native.inside(out, "TeamManagementStandings_statsDisplay", function (v) {
                return Object.assign({}, v, { children: context ? [h(Side, { key: "mp-season-side", team: Number(context[context.length - 1]), context: context })] : [] });
            });
        }

        // Nobody stays on a tab that is no longer there.
        function back() {
            opened.forEach(function (c) {
                if (c.base && c.state && c.state.toggledIndex === TAB)
                    c.setState({ toggledIndex: 0, context: undefined });
            });
            opened = [];
        }

        var names = Object.keys(PARTS);
        var ready = std.screen.view !== "TeamManagement" ? Promise.resolve(false)
            : Promise.all(names.map(function (n) { return std.game.require(PARTS[n]); })).then(function (found) {
                if (stopped || !found.every(function (m, i) { return m && m[names[i]]; }))
                    return false;
                game = {};
                names.forEach(function (n, i) { game[n] = found[i][n]; });
                wrapped = native.wrap(STANDINGS, "TeamManagementStandings", {
                    inner: true,
                    when: function (_props, self) { return list.length > 0 && !!self.state && self.state.selectedFormula === 1; },
                    render: draw
                });
                return wrapped.ready;
            }).then(function (there) { return !!there && !stopped; }, function () { return false; });

        var unwatch = store.watch(players, function (next) {
            var had = list.length;
            list = next;
            if (had && !list.length)
                back();
            if (wrapped)
                wrapped.redraw();
        });

        return {
            ready: ready,
            stop: function () {
                stopped = true;
                unwatch();
                back();
            }
        };
    }

    // After the last race the tab opens once by itself, from the hub's home screen and after the game's own messages.
    function createEnd(std, store, reader, native, tab, act) {
        var data = std.game.data;
        var nav = null;
        var screens = null;
        var closeReader = null;
        var retry = null;
        var tries = 0;
        var stopped = false;
        var offs = [];

        function seenKey(season) {
            var room = store.get() && store.get().room;
            return (room ? room.code : "") + ":" + season;
        }

        function seen(season, mark) {
            var room = store.get() && store.get().room;
            if (mark && act && typeof act.seasonSeen === "function")
                act.seasonSeen({ season: season });
            else if (!mark && room && typeof room.season_seen === "number" && room.season_seen >= season)
                return true;
            try {
                if (mark)
                    window.localStorage.setItem(SEEN, seenKey(season));
                return window.localStorage.getItem(SEEN) === seenKey(season);
            }
            catch (e) {
                return seen.last === seenKey(season) || (mark && !(seen.last = seenKey(season)));
            }
        }

        function done() {
            if (closeReader)
                closeReader();
            closeReader = null;
        }

        function again() {
            if (retry || ++tries > DIALOG_TRIES)
                return;
            retry = setTimeout(function () {
                retry = null;
                check();
            }, DIALOG_MS);
        }

        function over(season) {
            var next = data.get(["Races"], "nextRaceID", null);
            return season !== null && next !== null && (next === -1 || data.get(["Races", String(next)], "isF1Race", null) === false);
        }

        function check() {
            if (stopped || !nav || closeReader || !std.screen.is("hub") || players(store.get()).length < 2)
                return;
            var season = data.get(["SeasonStandings"], "currentSeasonID", null);
            if (!over(season) || seen(season))
                return;
            if (native.dialogOpen() || nav.get() !== screens.Dashboard)
                return again();
            var shown = false;
            closeReader = reader.open(function (s) {
                if (shown || !s.over || !s.finished || seen(s.season))
                    return;
                shown = true;
                seen(s.season, true);
                nav.set(screens.Standings, { deafultToggledIndex: TAB });
                done();
            });
            if (shown)
                done();
        }

        if (std.screen.view === "TeamManagement") {
            Promise.all([tab.ready, std.game.require(NAVIGATION), std.game.require(SCREENS)]).then(function (m) {
                if (stopped || !m[0] || !m[1] || !m[1].set || !m[1].get || !m[2] || !m[2].ScreenID)
                    return;
                nav = m[1];
                screens = m[2].ScreenID;
                offs.push(data.watch(["Races"], "nextRaceID", check));
                offs.push(std.events.on("screen", function () {
                    tries = 0;
                    done();
                    check();
                }));
                offs.push(store.watch(players, check));
            }, function () { return null; });
        }

        return {
            stop: function () {
                stopped = true;
                clearTimeout(retry);
                done();
                offs.forEach(function (o) {
                    if (typeof o === "function")
                        o();
                    else if (o && o.remove)
                        o.remove();
                });
            }
        };
    }

    return {
        id: "season",
        model: {
            players: players, raceTeams: raceTeams, sprintIsApart: sprintIsApart, summary: summary, gapText: gapText,
            progressText: progressText, compare: compare, pair: pair, spread: spread, chart: chart, heading: heading,
            isF1Standings: isF1Standings, points: points, ordinal: ordinal
        },
        mount: function (std, store, act) {
            var on = true;
            var release = Kit.use(std);
            var reader = createReader(std, store);
            var marks = createMarks(std, store);
            var tab = createTab(std, store, reader, marks.native);
            var end = createEnd(std, store, reader, marks.native, tab, act);
            return function () {
                if (!on)
                    return;
                on = false;
                end.stop();
                tab.stop();
                reader.stop();
                marks.remove();
                release();
            };
        }
    };
});
