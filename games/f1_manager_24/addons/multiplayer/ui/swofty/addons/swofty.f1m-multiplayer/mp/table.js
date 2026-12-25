// The host's result in a guest's own results page: the game draws its rows, driver and fastest lap as ever, from what the
// host's page has. Only the drawing changes; nothing is written into the guest's session or career.
define(["./native"], function (Native) {
    "use strict";

    var SUMMARY = "project/modules/raceWeekend/";
    var ROWS_MAX = 40;
    var READ_MS = 250;
    var MICRO = 1000000;
    var TIME_MAX = 100000 * MICRO;
    var POST = ["RaceSim", "PostRace"];
    // The game's own numbers: PostRaceTableType (key) and EWeekendStage (stage).
    var TABLES = {
        0: { stage: 9, kind: "race" },
        3: { stage: 12, kind: "sprint" },
        4: { stage: 1, kind: "practice", part: 1 },
        5: { stage: 2, kind: "practice", part: 2 },
        6: { stage: 4, kind: "practice", part: 3 },
        7: { stage: 5, kind: "qualifying", part: 1 },
        8: { stage: 6, kind: "qualifying", part: 2 },
        9: { stage: 7, kind: "qualifying", part: 3 },
        10: { stage: 14, kind: "sprint-qualifying", part: 1 },
        11: { stage: 15, kind: "sprint-qualifying", part: 2 },
        12: { stage: 16, kind: "sprint-qualifying", part: 3 }
    };
    var PAGES = {
        PostPracticeSummary: ["practice"],
        PostQualifyingSummary: ["qualifying", "sprint-qualifying"],
        PostSprintSummary: ["sprint"],
        PostRaceSummary: ["race"]
    };
    // What a row carries, in this order, as whole numbers: [name, the game's own name, least, most]. Times go in millionths
    // of a second, since the game's display doesn't round to a thousandth.
    var ID = ["id", "driverID", 1, 1000000];
    var GRID = ["grid", "gridPenalty", -1000, 1000];
    var LAPS = ["laps", "lapCount", 0, 1000];
    var time = function (name, prop) { return [name, prop, -TIME_MAX, TIME_MAX, true]; };
    var LAP = time("lap", "bestLapTime");
    var COLUMNS = {
        practice: [ID, GRID, LAP, ["tyre", "bestLapTyre", 0, 4], time("gap", "timeDeltaFromLead"), LAPS],
        qualifying: [ID, GRID, time("q1", "q1FastestLap"), time("q2", "q2FastestLap"), time("q3", "q3FastestLap"), LAPS, ["gone", "eliminationStatus", 0, 2], ["out", "retired", 0, 1]],
        race: [ID, GRID, LAP, LAPS, time("total", "totalRaceTime"), time("gap", "timeDeltaFromLead"), ["start", "startingPosition", 0, 1000], ["points", "pointGain", 0, 1000],
            ["penalty", "penaltyDuration", 0, 100000], ["out", "retired", 0, 2]]
    };
    COLUMNS["sprint-qualifying"] = COLUMNS.qualifying;
    COLUMNS.sprint = COLUMNS.race;
    var ITEMS = {
        practice: { module: SUMMARY + "postPracticeSummary/PostPracticeItem", name: "PostPracticeItem" },
        qualifying: { module: SUMMARY + "postQualifyingSummary/PostQualifyingItem", name: "PostQualifyingItem" },
        race: { module: SUMMARY + "postRaceSummary/PostRaceResultItem", name: "PostRaceResultItem" }
    };
    // The row's own marks, which follow the driver and not the place in the list.
    var MARKS = ["highlightedRow", "bestOfTheRest", "bestTime", "retired", "bestQ1", "bestQ2", "bestQ3", "eliminated", "eliminatedThisRound"];

    function list(v) {
        return Array.isArray(v) ? v : [];
    }

    function num(v) {
        return typeof v === "number" && isFinite(v) ? v : null;
    }

    function base(kind) {
        return kind === "sprint" ? "race" : kind === "sprint-qualifying" ? "qualifying" : kind;
    }

    // The table the page on screen shows, or null on every other page. The race's page opens a stage after the race.
    function typeAt(screen, stage) {
        var kinds = Object.prototype.hasOwnProperty.call(PAGES, screen) ? PAGES[screen] : [];
        var types = Object.keys(TABLES).filter(function (t) { return kinds.indexOf(TABLES[t].kind) >= 0 && (TABLES[t].part === undefined || TABLES[t].stage === stage); });
        return types.length === 1 ? Number(types[0]) : null;
    }

    function pathOf(table) {
        return POST.concat(table.kind === "practice" ? ["PracticeStandings", "P" + table.part] : table.kind === "qualifying" ? ["QualifyingStandings", "Standings"]
            : table.kind === "sprint-qualifying" ? ["SprintQualifyingStandings", "Standings"] : [table.kind === "sprint" ? "SprintStandings" : "PostRaceStandings"]);
    }

    // This game's own table, best first, as rows of named values. Times are in seconds.
    function read(std, type) {
        var data = std.game.data;
        var table = TABLES[type];
        var columns = COLUMNS[table.kind];
        var order = table.kind === "race" ? "racePosition" : "position";
        var get = function (at, props) {
            return list(data.children(at, { prop: "driverID", limit: ROWS_MAX })).map(function (key) { return data.getMany(at.concat(String(key)), props); })
                .filter(function (v) { return v && num(v.driverID) !== null; });
        };
        var retired = {};
        if (table.kind === "race")
            get(POST.concat("DriverStandings"), ["driverID", "retiredFromRace"]).forEach(function (v) { retired[v.driverID] = v.retiredFromRace === true; });
        return get(pathOf(table), columns.map(function (c) { return c[1]; }).concat(order, "isDisqualified"))
            .filter(function (v) { return num(v[order]) !== null; })
            .sort(function (a, b) { return a[order] - b[order]; })
            .map(function (v) {
                var row = {};
                columns.forEach(function (c) { row[c[0]] = v[c[1]] === true ? 1 : num(v[c[1]]) || 0; });
                if (row.out !== undefined)
                    row.out = v.isDisqualified === true ? 2 : row.out || (retired[v.driverID] ? 1 : 0);
                return row;
            });
    }

    function pack(type, rows) {
        var columns = COLUMNS[TABLES[type].kind];
        return { stage: TABLES[type].stage, rows: rows.slice(0, ROWS_MAX).map(function (r) {
            return columns.map(function (c) { return Math.min(c[3], Math.max(c[2], Math.round(r[c[0]] * (c[4] ? MICRO : 1)))); });
        }) };
    }

    // The host's rows for this table, or null when one value of them can't be right: then none of them is shown.
    function unpack(type, told) {
        var table = TABLES[type];
        if (!table || !told || told.stage !== table.stage || !list(told.rows).length || told.rows.length > ROWS_MAX)
            return null;
        var columns = COLUMNS[table.kind];
        var used = {};
        var rows = told.rows.map(function (r) {
            var fits = Array.isArray(r) && r.length === columns.length && !used[r[0]] && columns.every(function (c, i) { return num(r[i]) !== null && Math.round(r[i]) === r[i] && r[i] >= c[2] && r[i] <= c[3]; });
            if (!fits)
                return null;
            used[r[0]] = true;
            var row = {};
            columns.forEach(function (c, i) { row[c[0]] = c[4] ? r[i] / MICRO : r[i]; });
            return row;
        });
        return rows.every(Boolean) ? rows : null;
    }

    function above0(v) {
        return num(v) !== null && v > 0 ? v : 0;
    }

    // From an older room, which sends the host's order and best laps alone: the rest is this game's own where it can know it,
    // and left open (null) where not. Null when this game's own table says the same already.
    function fromOrder(type, order, own) {
        var table = TABLES[type];
        var kind = base(table.kind);
        var mine = {};
        own.forEach(function (r) { mine[r.id] = r; });
        if (!list(order).length || order.length !== own.length || !order.every(function (o) { return !!mine[o.driver]; }))
            return null;
        var lap = kind === "qualifying" ? "q" + table.part : "lap";
        var told = function (o, i) { return above0(o.lap) > 0 && !(kind === "qualifying" && own[i].gone && own[i].gone < table.part); };
        var alike = order.every(function (o, i) {
            return o.driver === own[i].id && (kind === "race" || !told(o, i) || Math.abs(o.lap - own[i][lap]) < 0.001);
        });
        if (alike)
            return null;
        var lead = above0(order[0].lap);
        return order.map(function (o, i) {
            var row = Object.assign({}, mine[o.driver]);
            if (told(o, i))
                row[lap] = o.lap;
            else if (kind !== "qualifying")
                row[lap] = 0;
            // The game's row shows a best lap only for a car that has done laps, and this game may have seen none of them.
            if (kind === "race")
                return Object.assign(row, { total: null, gap: null, points: null, laps: row.lap ? row.laps || 1 : 0 });
            // A car with a time here has done laps: none of its own means this game never saw them.
            if (!row.laps)
                Object.assign(row, { laps: null }, kind === "practice" ? { tyre: null } : {});
            if (kind === "practice")
                return Object.assign(row, { gap: lead && row.lap ? row.lap - lead : null });
            return Object.assign(row, { gone: own[i].gone });
        });
    }

    function best(rows, key) {
        return rows.reduce(function (a, r) { return r[key] > 0 && (!a || r[key] < a[key]) ? r : a; }, null);
    }

    // The driver the page shows beside its table, and their place.
    function leader(type, rows) {
        var table = TABLES[type];
        var kind = base(table.kind);
        var r = kind === "race" ? rows[0] : kind === "practice" ? rows.filter(function (x) { return x.lap > 0; })[0] : best(rows, "q" + table.part);
        return r ? { id: r.id, place: rows.indexOf(r) + 1 } : null;
    }

    function marks(type, rows, i, team) {
        var table = TABLES[type];
        var r = rows[i];
        var on = [team ? "highlightedRow" : ""];
        if (table.kind === "practice")
            on.push((leader(type, rows) || {}).id === r.id ? "bestOfTheRest" : "");
        else if (base(table.kind) === "race")
            on.push(best(rows, "lap") === r ? "bestTime" : "");
        else {
            on.push(r.out && !r.gone ? "retired" : "", r.gone ? "eliminated" : "", r.gone === table.part ? "eliminatedThisRound" : "");
            [1, 2, 3].forEach(function (q) { on.push(q <= table.part && best(rows, "q" + q) === r ? "bestQ" + q : ""); });
        }
        return on.filter(Boolean);
    }

    // `now()` is the result to show on this page, { type, rows }, or null; `mine(team)` says whether a team is the player's own.
    function wrap(std, native, now, mine) {
        var shown = [];
        var parts = {};

        function person(id) {
            return std.game.data.getMany(["DriverData", String(id)], ["driverFullName", "driverFirstName", "driverLastName", "isDriverNameReversed", "teamID", "staffID"]);
        }

        function at(self, kind) {
            var t = now();
            var i = t && base(TABLES[t.type].kind) === kind ? shown.indexOf(String(self.props.context)) : -1;
            return i >= 0 && i < t.rows.length ? { type: t.type, rows: t.rows, i: i, row: t.rows[i] } : null;
        }

        function propsOf(props, a) {
            var kind = base(TABLES[a.type].kind);
            var kept = String(props.modifiers || "").split(" ").filter(function (m) { return m && MARKS.indexOf(m) < 0; });
            var out = { modifiers: kept.concat(marks(a.type, a.rows, a.i, mine(person(a.row.id).teamID))).join(" ") };
            if (kind === "qualifying")
                Object.assign(out, { eliminationStatus: a.row.gone, retired: !!a.row.out && !a.row.gone });
            if (kind === "race")
                Object.assign(out, { retired: !!a.row.out, mostLaps: a.rows[0].laps, previousDriverContext: a.i ? props.previousDriverContext || props.context : undefined });
            return Object.assign(props, out);
        }

        function stateOf(state, a) {
            var kind = base(TABLES[a.type].kind);
            var part = TABLES[a.type].part;
            var r = a.row;
            var who = person(r.id);
            var out = Object.assign(state, { driverFullName: who.driverFullName, teamID: num(who.teamID) || 0, driverID: r.id, gridPenalty: r.grid || 0, position: a.i + 1 });
            if (kind === "practice")
                return Object.assign(out, { bestLapTime: r.lap, bestLapTyre: r.tyre || 0, timeDeltaFromLead: r.gap || 0, lapCount: r.laps === null ? 1 : r.laps });
            if (kind === "qualifying")
                return Object.assign(out, { q1FastestLap: r.q1, q2FastestLap: r.q2, q3FastestLap: r.q3, lapCount: r.laps || 0, eliminatedPreviously: r.gone > 0 && r.gone < part });
            return Object.assign(out, { bestLapTime: r.lap, lapCount: r.laps, totalRaceTime: r.total || 0, timeInterval: a.i ? (r.gap || 0) - (a.rows[a.i - 1].gap || 0) : 0, racePosition: a.i + 1,
                startingPosition: r.start, positionChange: r.start - a.i, pointGain: r.points || 0, timePenalty: r.penalty });
        }

        // What nobody told says so: never a 0 or a hard tyre.
        function open(tree, a) {
            var cells = { tyre: "PostPracticeItem_tyre", gap: "gap", laps: "laps", total: "time", points: "points" };
            return Object.keys(cells).filter(function (k) { return a.row[k] === null && !(k === "total" && a.row.out); }).reduce(function (t, k) {
                return Native.inside(t, cells[k], function (cell) {
                    var behind = Array.prototype.slice.call(cell.children || []).filter(function (v) { return Native.hasClass(v, "PostQualifyingItem_redShading"); });
                    return Native.rebuild(cell, cell.attributes, behind.concat("-"));
                });
            }, tree);
        }

        var handles = Object.keys(ITEMS).map(function (kind) {
            var item = ITEMS[kind];
            std.game.require(item.module).then(function (m) { parts[kind] = m && m[item.name]; }, function () { return null; });
            return native.wrap(item.module, item.name, {
                inner: true,
                when: function (_props, self) { return !!at(self, kind); },
                props: function (props, self) { return propsOf(props, at(self, kind)); },
                state: function (state, self) { return stateOf(state, at(self, kind)); },
                render: function (tree, c) { return open(tree, at(c.self, kind)); }
            });
        });
        handles.push(native.wrap(SUMMARY + "postPracticeSummary/FastestPracticeDriver", "FastestPracticeDriver", {
            inner: true,
            when: function () { var t = now(); return !!t && !!leader(t.type, t.rows); },
            state: function (state) {
                var t = now();
                var first = leader(t.type, t.rows);
                var who = person(first.id);
                return Object.assign(state, { driverFirstName: who.driverFirstName, driverLastName: who.driverLastName, isNameReversed: who.isDriverNameReversed,
                    teamID: num(who.teamID) || 0, staffID: num(who.staffID) || 0, racePosition: first.place });
            }
        }));
        var fastest = function () {
            var t = now();
            return t && base(TABLES[t.type].kind) === "race" ? best(t.rows, "lap") : null;
        };
        handles.push(native.wrap(SUMMARY + "postRaceSummary/FastestLapTile", "FastestLapTile", {
            inner: true,
            when: function () { return !!fastest(); },
            props: function (props) { var r = fastest(); return Object.assign(props, { lapTime: r.lap, driverID: r.id }); },
            state: function (state) {
                var who = person(fastest().id);
                return Object.assign(state, { driverFullName: who.driverFullName, teamID: num(who.teamID) || 0 });
            }
        }));

        return {
            handles: handles,
            knows: function (id) { return !!person(id).driverFullName; },
            // Called at each draw of the game's table, before its rows draw. A page that has no rows of its own, as after a
            // rejoin, gets as many as the host has.
            table: function (tree, props) {
                var t = now();
                var items = list(props.tableItems);
                shown = items.map(function (v) { return String(v && v.attributes && v.attributes.context); });
                if (!t || t.type !== props.tableType || items.length === t.rows.length)
                    return tree;
                var table = TABLES[t.type];
                var Item = parts[base(table.kind)];
                if (!Item) {
                    shown = [];
                    return tree;
                }
                var paths = t.rows.map(function (_, i) { return pathOf(table).concat(String(i)); });
                shown = paths.map(String);
                return Native.inside(tree, "PostRaceTable_table", function (pane) {
                    return Native.rebuild(pane, pane.attributes, paths.map(function (path) {
                        var more = table.part ? { currentStage: table.stage, eliminationStatus: 0 } : {};
                        return std.h(Item, Object.assign({ key: "host-" + path[path.length - 1], context: path, isSprint: table.kind === "sprint-qualifying", modifiers: table.kind === "sprint" ? "sprintResults" : "" }, more));
                    }));
                });
            }
        };
    }

    return {
        TABLES: TABLES, READ_MS: READ_MS, SCREENS: Object.keys(PAGES),
        typeAt: typeAt, read: read, pack: pack, unpack: unpack, fromOrder: fromOrder, leader: leader, wrap: wrap
    };
});
