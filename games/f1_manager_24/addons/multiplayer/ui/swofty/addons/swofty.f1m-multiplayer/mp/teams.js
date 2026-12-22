// Who runs which team, for the screens that show or tell it: the seats, their drivers, what changed and its words.
// Teams are picked in the launcher; nothing here picks one.
define([], function () {
    "use strict";

    var CUSTOM_TEAM = 32;
    var F1_TEAMS = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10];
    var LOCALISATION = "common/core/Localisation";
    var NAMES = "project/utils/LocalisationUtil";

    function list(v) {
        return Array.isArray(v) ? v : [];
    }

    function isTeam(team) {
        return typeof team === "number" && team > 0;
    }

    // The part of the room this lane reads: the live list, or the room's own before its career plays. Null while there
    // is neither, which is no change.
    function seats(state) {
        var room = state && state.room;
        var live = room && state.live;
        var members = live && Array.isArray(live.members) ? live.members : room && room.members;
        if (!Array.isArray(members))
            return null;
        return {
            code: String(room.code || ""),
            me: (live && live.me) || room.user,
            names: room.team_names || {},
            members: members.map(function (m) {
                return {
                    id: m.id || m.user, name: m.name || "A player", host: !!m.host, away: m.connected === false,
                    spectator: !!m.spectator, team: isTeam(m.team) && !m.spectator ? m.team : null
                };
            })
        };
    }

    function grid(room) {
        var all = room ? room.members : [];
        var seated = all.filter(function (m) { return m.team !== null; });
        var held = seated.map(function (m) { return m.team; });
        return {
            seated: seated.filter(function (m) { return m.host; }).concat(seated.filter(function (m) { return !m.host; })),
            unseated: all.filter(function (m) { return m.team === null && !m.spectator; }),
            watching: all.filter(function (m) { return m.spectator; }),
            free: F1_TEAMS.filter(function (t) { return held.indexOf(t) < 0; })
        };
    }

    function byId(room, id) {
        return room.members.filter(function (m) { return m.id === id; })[0] || null;
    }

    function holder(room, team) {
        return room.members.filter(function (m) { return m.team === team; })[0] || null;
    }

    // What changed between two reads of one room. A first read and a read of another room change nothing.
    function changes(before, after) {
        if (!before || !after || before.code !== after.code)
            return [];
        var out = [];
        after.members.forEach(function (m) {
            var was = byId(before, m.id);
            if (m.team === null || (was && was.team === m.team))
                return;
            var had = holder(before, m.team);
            var from = was ? was.team : null;
            out.push({
                kind: had ? "handed" : from !== null ? "moved" : "taken",
                id: m.id, name: m.name, me: m.id === after.me, team: m.team, from: from,
                fromFree: from !== null && !holder(after, from), had: had ? had.name : null
            });
        });
        before.members.forEach(function (m) {
            var now = byId(after, m.id);
            if (m.team === null || holder(after, m.team) || (now && now.team !== null))
                return;
            out.push({ kind: "freed", id: m.id, name: m.name, me: m.id === after.me, team: m.team, from: null, left: !now, had: null });
        });
        return out;
    }

    function wording(change, team) {
        var who = change.me ? "You" : change.name;
        if (change.kind === "freed")
            return { title: team(change.team) + " is free", sub: change.left ? change.name + " left the room." : who + " no longer " + (change.me ? "run" : "runs") + " it." };
        var sub = null;
        if (change.kind === "handed")
            sub = change.had + " ran it before.";
        else if (change.kind === "moved")
            sub = who + " ran " + team(change.from) + " before." + (change.fromFree ? " That team is free now." : "");
        return { title: who + " " + (change.me ? "run " : "runs ") + team(change.team), sub: sub };
    }

    function bare(text) {
        return typeof text === "string" && text.trim() && text !== "undefined" && !/^\[.*\]$/.test(text) ? text : null;
    }

    // The game's own name first: the career's database keeps names the game no longer shows, such as AlphaTauri.
    function teamName(names, team, game) {
        return bare(game && game.team(team)) || (team === CUSTOM_TEAM ? "Created team" : bare(names && names[team])) || "Team " + team;
    }

    function join(words) {
        return words.length < 2 ? words.join("") : words.slice(0, -1).join(", ") + " and " + words[words.length - 1];
    }

    function gameWords(std, ready) {
        var localisation = null;
        var util = null;
        var say = function (text) {
            try {
                return text && localisation ? localisation.translate(text) : null;
            } catch (e) {
                return null;
            }
        };
        if (std.game && typeof std.game.require === "function")
            Promise.all([std.game.require(LOCALISATION), std.game.require(NAMES)]).then(function (m) {
                localisation = m[0] && typeof m[0].translate === "function" ? m[0] : null;
                util = m[1] && typeof m[1].teamName === "function" ? m[1] : null;
                ready();
            }).then(null, function () { return null; });
        return {
            // A name typed by a player has no brackets, and the game's translate() only takes keys.
            person: function (text) { return /^\[.*\]$/.test(String(text || "")) ? bare(say(text)) : bare(text); },
            team: function (team) {
                if (!util)
                    return null;
                try {
                    var key = util.teamName(team, false);
                    return /^\[.*\]$/.test(String(key || "")) ? say(key) : key;
                } catch (e) {
                    return null;
                }
            }
        };
    }

    // The two race drivers of each team, from the game's own data. A car reads undefined until the game says who
    // drives it, and null when nobody does.
    function lineups(std, changed) {
        var data = std.game && std.game.data;
        var teams = {};

        function clear(watch) {
            if (watch && typeof watch.remove === "function")
                watch.remove();
        }

        function car(team, prop) {
            var it = { name: undefined, person: null, id: undefined, watch: null, over: false };
            it.watch = data.watch(["Teams", "TeamsList", String(team)], prop, function (id) {
                if (it.over || id === it.id)
                    return;
                it.id = id;
                clear(it.person);
                it.person = null;
                it.name = typeof id === "number" && id <= 0 ? null : undefined;
                if (typeof id === "number" && id > 0)
                    it.person = data.watch(["Staff", String(id)], "lastName", function (name) {
                        if (it.over || it.id !== id)
                            return;
                        it.name = name || undefined;
                        changed();
                    });
                changed();
            });
            return it;
        }

        function drop(team) {
            teams[team].forEach(function (it) {
                it.over = true;
                clear(it.person);
                clear(it.watch);
            });
            delete teams[team];
        }

        return {
            follow: function (wanted) {
                if (!data || typeof data.watch !== "function")
                    return;
                Object.keys(teams).forEach(function (t) { if (wanted.indexOf(Number(t)) < 0) drop(t); });
                wanted.forEach(function (t) { if (!teams[t]) teams[t] = [car(t, "driver1ID"), car(t, "driver2ID")]; });
            },
            of: function (team) { return (teams[team] || []).map(function (it) { return it.name; }); },
            stop: function () { Object.keys(teams).forEach(drop); }
        };
    }

    return {
        id: "teams",
        model: {
            seats: seats, grid: grid, changes: changes, words: gameWords, wording: wording, teamName: teamName,
            join: join, lineups: lineups
        }
    };
});
