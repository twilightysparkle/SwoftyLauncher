// The short texts of the game's main button: what a player does right now, who the room waits for, and what still fits.
define([], function () {
    "use strict";

    // The room in the button's two rows, in units of their type size: 24.3rem of 1.333rem and of 0.889rem type, less a rest.
    var TITLE_ROW = 17;
    var ROW = 26;
    var NAME_MAX = 16;

    var STEPS = {
        targets: "is choosing race targets", overview: "is on the weekend overview", setup: "is setting up", options: "is choosing the session",
        simulating: "is simulating", session: "is in the session", results: "is on the results"
    };
    var PLACES = {
        inbox: "is reading mail", calendar: "is in the calendar", circuits: "is on the circuits", factory: "is in the factory",
        drivers: "is with the drivers", staff: "is with the staff", scouting: "is scouting", facilities: "is at the facilities",
        board: "is with the board", finances: "is in the finances", standings: "is on the standings"
    };

    function list(v) {
        return Array.isArray(v) ? v : [];
    }

    function own(all, key) {
        return typeof key === "string" && Object.prototype.hasOwnProperty.call(all, key) ? all[key] : null;
    }

    function names(people) {
        var all = people.map(function (p) { return p.name || "a player"; });
        if (all.length < 2)
            return all[0] || "";
        if (all.length > 3)
            all = all.slice(0, 2).concat([all.length - 2 + " more"]);
        return all.slice(0, -1).join(", ") + " and " + all[all.length - 1];
    }

    // Whose games still load the race that the host's holds before its lights: { ids, names, text }, or null. This player's
    // own is left out. A long list names two.
    function stillLoading(live) {
        var race = live && live.race;
        var ids = race ? list(Array.isArray(race.loading) ? race.loading : race.lights && race.lights.waiting_for) : [];
        ids = ids.filter(function (id) { return id !== live.me; });
        if (!ids.length)
            return null;
        var said = ids.slice(0, 2).map(function (id) {
            var m = list(live.members).filter(function (one) { return one.id === id; })[0];
            var letters = Array.from(String((m && m.name) || "a player"));
            return letters.length > NAME_MAX ? letters.slice(0, NAME_MAX - 1).join("").trim() + "…" : letters.join("");
        });
        if (ids.length > 2)
            said = [said.join(", "), ids.length - 2 + " more"];
        return { ids: ids, names: said.join(" and "), text: "Waiting for " + said.join(" and ") + " to load" };
    }

    // How wide a text is at least taken to be. It is guessed high: the game cuts off what doesn't fit.
    function width(text) {
        return String(text).split("").reduce(function (sum, c) {
            if (c.charCodeAt(0) >= 0x2e80 || /[WMmw@%]/.test(c))
                return sum + 1;
            if (/[ .,'iIlj]/.test(c))
                return sum + 0.36;
            return sum + (c !== c.toLowerCase() ? 0.76 : 0.62);
        }, 0);
    }

    // The first of the texts that fits, or the last one.
    function fit(limit, texts) {
        return texts.filter(function (t) { return t && width(t) <= limit; })[0] || texts[texts.length - 1];
    }

    // The players by name, or by number where the names don't fit the button's second row.
    function row(before, people, after) {
        return fit(ROW, [before + names(people) + after, before + (people.length === 1 ? "1 player" : people.length + " players") + after]);
    }

    // What this player does, after the name, or null when the room doesn't say. `mine`: the career is this player's own.
    function doing(m, mine) {
        if (!m)
            return null;
        if (m.connected === false)
            return "is away";
        if (m.blocked)
            return "can't play";
        if (m.career === "loading")
            return mine ? "is loading your career" : "is loading the career";
        if (m.career === "coming")
            return mine ? "waits for your career" : "waits for the career";
        return own(STEPS, m.step) || own(PLACES, m.where);
    }

    function says(m, mine) {
        var what = doing(m, mine);
        var text = what && (m.name || "A player") + " " + what;
        return text && width(text) <= ROW ? text : null;
    }

    // Who the room waits for: one player with what it is doing, several by name.
    function waiting(people, mine) {
        return (people.length === 1 && says(people[0], mine)) || row("Waiting for ", people, "");
    }

    function forHost(host) {
        return fit(TITLE_ROW, ["Waiting for " + ((host && host.name) || "the host"), "Waiting for the host"]);
    }

    function loading(host) {
        return fit(TITLE_ROW, [host && host.name ? "Loading " + host.name + "'s career" : "", "Loading the host's career"]);
    }

    // The words while everyone goes into the race weekend together, or null. `open`: the press is the player's own again.
    function entering(e, me, host, members) {
        if (!e || !me)
            return null;
        if (e.step === "you")
            return e.go ? { label: "Everyone is ready", sub: "Into the race weekend" } : { label: "To the race weekend", sub: "Everyone is ready", open: true };
        if (e.step === "loading") {
            var ids = list(e.waiting_for);
            if (ids.indexOf(me.id) >= 0 && !me.host)
                return { label: loading(host), sub: "Everyone is ready" };
            var slow = members.filter(function (m) { return m.id !== me.id && ids.indexOf(m.id) >= 0; });
            return { label: "Everyone is ready", sub: slow.length ? row("", slow, slow.length > 1 ? " load the career" : " loads the career") : "Loading the career" };
        }
        if (e.step === "host")
            return { label: "Everyone is ready", sub: me.host ? "Into the race weekend" : fit(ROW, [((host && host.name) || "The host") + " goes in first", "The host goes in first"]) };
        return { label: "Everyone is ready", sub: "Putting the careers together" };
    }

    // The words of the Continue that ends the results, or null where the room doesn't share this page. `page.kept`: this
    // player has pressed it, and the game doesn't know yet. `next` names the next session.
    function leaving(r, page, next) {
        var t = r.race && r.race.together;
        if (!t || !t.results)
            return null;
        var there = t.screen === page.screen && t.stage === page.stage;
        var asked = there ? r.members.filter(function (m) { return list(t.asked).indexOf(m.id) >= 0; }) : [];
        var ready = function (m) { return list(t.ready).indexOf(m.id) >= 0 || (m.id === r.me.id && page.kept); };
        var missing = asked.filter(function (m) { return !ready(m) && m.id !== r.me.id; });
        var n = asked.length > 1 ? ", " + asked.filter(ready).length + " of " + asked.length : "";
        var others = missing.length || !r.host ? missing : [r.host];
        if (page.kept) {
            var waits = row("Waiting for ", others.filter(function (m) { return m.id !== r.me.id; }), "");
            return r.isHost && t.may_go && missing.length ? { label: fit(TITLE_ROW, ["Go on without " + names(missing), "Go on"]), subLabel: waits }
                : { label: "Ready" + n, subLabel: missing.length || !r.isHost ? waits : "Everyone is ready", disabled: true };
        }
        if (!n)
            return null;
        var hostWaits = !r.isHost && r.host && ready(r.host);
        var out = { label: "Continue" + n };
        if (hostWaits)
            out.subLabel = fit(ROW, [(r.host.name || "The host") + " waits for you", "The host waits for you"]);
        else if (next)
            out.subLabel = "Next is " + next;
        return out;
    }

    return { TITLE_ROW: TITLE_ROW, ROW: ROW, names: names, width: width, fit: fit, row: row, doing: doing, says: says, waiting: waiting,
        forHost: forHost, loading: loading, stillLoading: stillLoading, entering: entering, leaving: leaving };
});
