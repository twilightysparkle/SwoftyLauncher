// Deals between players as a negotiation table: both teams face each other, the terms stand between them, and a deal
// is only called done when the room's own deal book says so.
define(["./kit", "./motion", "./hub"], function (Kit, Motion, Hub) {
    "use strict";

    var DAY_MS = 24 * 3600 * 1000;
    var TTL_MS = 3 * DAY_MS;
    var LATE_MS = 15000;
    var DIALOG_MS = 1000;
    var CLOCK_MS = 30000;
    var PER_PAGE = 7;
    var SCREEN = 9002;
    var HOME = 1;
    var MONEY_MAX = 10000000000;
    var OPEN_MAX = 5;
    var AERO_PARTS = ["3", "4", "5", "6", "7", "8"];
    var MODAL_FOCUS = 16;
    var DIALOG_GOOD = 3;
    var DIALOG_BAD = 1;
    var KINDS = {
        loan: "Driver loan", reserve_loan: "Reserve loan", swap: "Driver swap",
        design: "Design copy", engine_supply: "Engine supply", hire: "Driver hire"
    };
    var OFFERS = [
        { kind: "loan", note: "A driver races for the other team, then comes back" },
        { kind: "reserve_loan", note: "A reserve driver races one weekend for the other team" },
        { kind: "swap", note: "One of your drivers for one of theirs" },
        { kind: "hire", note: "A driver changes teams for good" }
    ];
    // The room module can't carry out design copies and engine supplies rightly yet: they are drawn, but nobody can offer or accept one.
    var NOT_YET = "This kind of offer isn't available yet.";
    var REASONS = {
        lineup: "A team would be left without two race drivers.",
        cash: "A team can't pay for it.",
        no_team: "One of the managers has no team in this career.",
        not_here: "The driver left the team before the deal could start.",
        not_driver: "This person is not a driver.",
        not_human: "One of the teams has no player any more.",
        retired: "The driver has retired.",
        expired: "The driver's contract has run out.",
        same_team: "Both sides are the same team now.",
        season_passed: "The season it was for is over.",
        not_found: "The design is gone.",
        design_not_owned: "The team doesn't own this design any more.",
        design_unfinished: "The design isn't finished yet.",
        no_engine: "The team has no engine to supply.",
        hire_off: "The host has turned driver hires off."
    };

    function available(kind) {
        return OFFERS.some(function (o) { return o.kind === kind; });
    }

    function list(v) {
        return Array.isArray(v) ? v : [];
    }

    function num(v) {
        return typeof v === "number" && isFinite(v) ? v : 0;
    }

    function plural(n, one, many) {
        return n + " " + (n === 1 ? one : many);
    }

    function clean(text) {
        return String(text === undefined || text === null ? "" : text).replace(/[\[\]{}|<>]/g, "").replace(/\s+/g, " ").trim();
    }

    function liveOf(state) {
        return (state && state.room && state.live) || null;
    }

    function memberOf(state, id) {
        var live = liveOf(state);
        return list(live && live.members).filter(function (m) { return m.id === id; })[0] || null;
    }

    function nameOf(state, id) {
        var m = memberOf(state, id);
        return clean(m && m.name) || "A player";
    }

    function teamOf(state, id) {
        var m = memberOf(state, id);
        return m && typeof m.team === "number" && m.team > 0 ? m.team : null;
    }

    function teamNameOf(state, id) {
        var team = teamOf(state, id);
        var room = (state && state.room) || {};
        if (!team)
            return nameOf(state, id) + "'s team";
        if (room.team_names && room.team_names[team])
            return clean(room.team_names[team]);
        var seat = list(room.members).concat(list(room.open_seats)).filter(function (s) { return s.team === team; })[0];
        return clean(seat && seat.team_name) || nameOf(state, id) + "'s team";
    }

    function plainMoney(value) {
        return "$" + String(Math.abs(Math.round(value))).replace(/\B(?=(\d{3})+(?!\d))/g, ",");
    }

    // The room's book is the truth. Topics only add what the book leaves out: when an offer came, who closed it and why.
    function book(state) {
        var live = liveOf(state);
        if (!live)
            return [];
        var me = live.me;
        var byId = {};
        var known = {};
        var extra = {};
        list(live.deals).forEach(function (d) {
            if (d && d.id !== undefined && d.kind)
                known[d.id] = byId[d.id] = d;
        });
        list(state.topics || live.topics).forEach(function (t) {
            var b = t && t.body;
            if (!b || b.id === undefined || String(t.topic).indexOf("deals.") !== 0)
                return;
            var x = extra[b.id] || (extra[b.id] = {});
            if (b.kind && !known[b.id])
                byId[b.id] = b;
            if (t.topic === "deals.offer" || t.topic === "deals.offered" || t.topic === "deals.counter") {
                x.at = num(t.at) || null;
                x.revision = num(b.revision);
            }
            if (t.topic === "deals.decline")
                x.closer = "them";
            if (t.topic === "deals.applied") {
                x.outcome = { status: b.status, reason: b.reason, text: b.summary };
                if (!known[b.id] && byId[b.id] && b.status)
                    byId[b.id] = Object.assign({}, byId[b.id], { status: b.status });
            }
        });
        return Object.keys(byId).map(function (id) {
            var x = extra[id] || {};
            var d = byId[id];
            var outcome = d.outcome || (x.outcome && x.outcome.status === d.status ? x.outcome : null);
            return Object.assign({}, d, {
                terms: d.terms || {},
                at: x.revision === num(d.revision) ? x.at || null : null,
                closer: d.closed_by ? (d.closed_by === me ? "me" : "them") : x.closer || null,
                outcome: outcome
            });
        }).filter(function (d) {
            return d.from === me || d.to === me;
        }).sort(function (a, b) { return Number(b.id) - Number(a.id); });
    }

    function isOpen(deal) {
        return deal.status === "offered" || deal.status === "ready";
    }

    function mine(deal, me) {
        return deal.status === "offered" && deal.by !== me;
    }

    function otherOf(deal, me) {
        return deal.from === me ? deal.to : deal.from;
    }

    function ctxOf(state, opts) {
        var o = opts || {};
        var live = liveOf(state);
        return {
            me: live ? live.me : null,
            name: function (id) { return nameOf(state, id); },
            team: function (id) { return teamOf(state, id); },
            teamName: function (id) { return teamNameOf(state, id); },
            driver: function (staff) { return clean(o.driver && o.driver(staff)) || "The driver"; },
            money: function (v) { return (o.money && o.money(v)) || plainMoney(v); }
        };
    }

    function subject(deal, c) {
        var t = deal.terms;
        var to = c.teamName(deal.to);
        switch (deal.kind) {
        case "loan": return { title: c.driver(t.staff), sub: "On loan to " + to + " for " + plural(num(t.weeks), "race weekend", "race weekends") };
        case "reserve_loan": return { title: c.driver(t.staff), sub: "Races one weekend for " + to };
        case "swap": return { title: c.driver(t.give) + " for " + c.driver(t.get), sub: "The two drivers change teams" };
        case "design": return { title: designName(deal), sub: c.teamName(deal.from) + " gives " + to + " a copy" };
        case "engine_supply": return { title: c.teamName(deal.from) + " engines", sub: "For " + to + " in season " + num(t.season) };
        case "hire": return { title: c.driver(t.staff), sub: "Leaves for " + to };
        default: return { title: "Deal", sub: c.teamName(deal.from) + " and " + to };
        }
    }

    function designName(deal) {
        return clean(deal.design_name) || "Part design " + num(deal.terms.design);
    }

    // What one side puts on the table, in a few words.
    function gives(deal, id, c) {
        var t = deal.terms;
        var giver = id === deal.from;
        var pays = function (v, tail) { return num(v) ? c.money(num(v)) + (tail || "") : ""; };
        switch (deal.kind) {
        case "swap":
            var cash = pays(giver ? Math.max(0, num(t.cash)) : Math.max(0, -num(t.cash)));
            return c.driver(giver ? t.give : t.get) + (cash ? " and " + cash : "");
        case "design": return giver ? "A copy of " + designName(deal) : pays(t.fee) || "Nothing";
        case "engine_supply": return giver ? "Engines for season " + num(t.season) : pays(t.fee_per_race, " a race weekend") || "Nothing";
        case "hire": return giver ? c.driver(t.staff) : "A seat for good";
        case "loan": return giver ? c.driver(t.staff) : [pays(t.fee), num(t.wage_share) ? num(t.wage_share) + "% of the salary" : ""].filter(Boolean).join(" and ") || "Nothing";
        case "reserve_loan": return giver ? c.driver(t.staff) : (num(t.fee) ? pays(t.fee) + " and the salary" : "The salary");
        default: return "";
        }
    }

    function listNote(deal, c) {
        return (KINDS[deal.kind] || "Deal") + " with " + c.name(otherOf(deal, c.me)) +
            (deal.kind === "swap" ? "" : ", " + c.teamName(deal.from) + " to " + c.teamName(deal.to));
    }

    function seasonOf(state) {
        var live = liveOf(state);
        var year = parseInt(String((live && live.day && live.day.date) || ""), 10);
        return year >= 1950 && year <= 2200 ? year : null;
    }

    // Why this player can't start any offer now, or null. The numbers are the room's own limits.
    function startProblem(state, deals) {
        var live = liveOf(state);
        if (!live)
            return "You are not in a room.";
        var me = memberOf(state, live.me);
        if (linkProblem(state))
            return linkProblem(state);
        if (me && me.spectator)
            return "You only watch in this room.";
        if (!teamOf(state, live.me))
            return "You need a team first.";
        if (deals.filter(function (d) { return d.by === live.me && isOpen(d); }).length >= OPEN_MAX)
            return "You already have " + OPEN_MAX + " open offers. Take one back or wait for an answer.";
        return null;
    }

    function partners(state) {
        var live = liveOf(state);
        return list(live && live.members).filter(function (m) { return m.id !== live.me; }).map(function (m) {
            var team = teamOf(state, m.id);
            return { id: m.id, name: nameOf(state, m.id), team: team, teamName: team ? teamNameOf(state, m.id) : null,
                why: m.spectator ? "Only watches" : m.connected === false ? "Not in the room right now" : team ? null : "Has no team yet" };
        });
    }

    function offerKinds(state) {
        var live = liveOf(state) || {};
        return OFFERS.map(function (o) {
            var why = o.kind === "hire" && live.hire_on !== true ? "Hires are off in this career."
                : null;
            return { kind: o.kind, title: KINDS[o.kind], note: o.note, why: why };
        });
    }

    // `roster` is a team's drivers: { staff, name, race, retired, licence }, with reserve: false when it surely has none.
    function driverProblem(kind, driver, roster, deals) {
        if (driver.retired === true)
            return "Has retired";
        if (driver.licence === false)
            return "Has no super licence";
        if (deals.some(function (d) { return d.status === "applied" && (d.kind === "loan" || d.kind === "reserve_loan") && num(d.terms.staff) === driver.staff; }))
            return "Is on loan right now";
        if (kind === "reserve_loan" && driver.race)
            return "Is a race driver. Use a driver loan";
        if ((kind === "loan" || kind === "hire") && driver.race && roster.reserve === false)
            return "The team has no reserve to take the seat";
        return null;
    }

    function designProblem(design) {
        if (design.done === false)
            return "Isn't finished yet";
        return design.now === 0 && design.next === 0 ? "No longer allowed on the car" : null;
    }

    function firstTerms(make, season) {
        switch (make.kind) {
        case "loan": return { staff: make.staff, weeks: 3, wage_share: 100, fee: 0 };
        case "reserve_loan": return { staff: make.staff, fee: 0 };
        case "swap": return { give: make.give, get: make.get, cash: 0, effective_season: null };
        case "design": return { design: make.design, fee: 1000000 };
        case "engine_supply": return { season: season, fee_per_race: 200000 };
        case "hire": return { staff: make.staff, salary: num(make.salary) || 1000000 };
        default: return {};
        }
    }

    // The offer as a deal the page can draw before the room has it.
    function draftOf(make, me, season) {
        var gives = make.side !== "get";
        return { id: "draft", kind: make.kind, from: gives ? me : make.who, to: gives ? make.who : me, by: me, status: "draft", revision: 0,
            note: "", terms: make.terms || {}, design_name: make.name || null, season: season };
    }

    function offerBody(make, ref) {
        var terms = {};
        Object.keys(make.terms).forEach(function (k) { if (make.terms[k] !== null) terms[k] = make.terms[k]; });
        return { ref: ref, "with": make.who, kind: make.kind, side: make.side === "get" ? "get" : "give", terms: terms };
    }

    // The room's own word that it has the offer: its answer with our number, or the deal itself in its book.
    function confirmed(state, sent) {
        var live = liveOf(state);
        if (!live)
            return null;
        var hit = list(state.topics || live.topics).filter(function (t) {
            return t && t.topic === "deals.offered" && t.body && t.body.ref === sent.ref;
        })[0];
        if (hit)
            return hit.body.id;
        var d = sent.draft;
        var own = list(live.deals).filter(function (x) {
            return x && !sent.known[x.id] && x.by === live.me && x.kind === d.kind && x.from === d.from && x.to === d.to &&
                Object.keys(d.terms).every(function (k) { return (d.terms[k] || 0) === ((x.terms || {})[k] || 0); });
        })[0];
        return own ? own.id : null;
    }

    // "The host's game refused your deals.offer order: why" is how the room answers a topic it doesn't take.
    function refusal(notice) {
        if (!notice || notice.kind !== "order_refused")
            return null;
        if (typeof notice.command === "string" && typeof notice.reason === "string")
            return notice.command.indexOf("deals.") === 0 ? { topic: notice.command, text: refusedText(notice.reason) } : null;
        var m = /refused your (deals\.[a-z]+) order: ?([\s\S]*)$/.exec(String(notice.text || ""));
        return m ? { topic: m[1], text: refusedText(m[2]) } : null;
    }

    function refusedText(text) {
        var t = clean(text);
        if (/the room has too many/.test(t))
            return "The room has too many open deals. Answer some first.";
        if (/you have \d+ open deals/.test(t))
            return "You already have " + OPEN_MAX + " open offers. Take one back first.";
        if (/isn't in the room/.test(t))
            return "This player isn't in the room any more.";
        if (/^hiring /.test(t))
            return "Hires are off in this career.";
        if (/^rate limited/.test(t))
            return "That was too fast. Wait a few seconds.";
        if (!t)
            return "The room refused it.";
        t = t.charAt(0).toUpperCase() + t.slice(1);
        return /[.!?]$/.test(t) ? t : t + ".";
    }

    function term(key, label, value, note, edit) {
        return { key: key, label: label, value: value, note: note || null, edit: edit || null };
    }

    function moneyStep(v) {
        var n = Math.abs(num(v));
        return n >= 10000000 ? 1000000 : n >= 1000000 ? 250000 : 100000;
    }

    function lines(deal, c) {
        var t = deal.terms;
        var giver = c.teamName(deal.from);
        var taker = c.teamName(deal.to);
        var cost = function (key, label, note) {
            var free = !num(t[key]);
            return term(key, label, free ? "Nothing" : c.money(t[key]), free ? null : note, { min: 0, max: MONEY_MAX, money: true });
        };
        switch (deal.kind) {
        case "loan":
            return [
                term("weeks", "Race weekends", String(num(t.weeks)), "Then the driver goes back to " + giver, { min: 1, max: 60, step: 1 }),
                cost("fee", "Loan fee", taker + " pays " + giver + " once"),
                term("wage_share", "Salary", num(t.wage_share) + "%", taker + " pays this part, " + giver + " the rest", { min: 0, max: 100, step: 5 })
            ];
        case "reserve_loan":
            return [
                term("weeks", "Race weekends", "1", "Then the driver goes back to " + giver),
                cost("fee", "Loan fee", taker + " pays " + giver + " once"),
                term("wage_share", "Salary", "100%", taker + " pays it for the weekend")
            ];
        case "swap":
            var cash = num(t.cash);
            return [
                term("cash", "Money on top", cash ? c.money(Math.abs(cash)) : "Nothing",
                    cash ? (cash > 0 ? giver : taker) + " pays " + (cash > 0 ? taker : giver) : null, { min: -MONEY_MAX, max: MONEY_MAX, money: true }),
                term("effective_season", "Starts", t.effective_season ? "Season " + t.effective_season : "Next day", null,
                    deal.status === "draft" && deal.season ? { options: [null, deal.season + 1] } : null)
            ];
        case "design":
            return [
                term("design", "Design", designName(deal), giver + " keeps its own"),
                cost("fee", "Price", taker + " pays " + giver + " once")
            ];
        case "engine_supply":
            return [
                term("season", "Season", String(num(t.season)), "Ends with the season",
                    deal.status === "draft" && deal.season ? { options: [deal.season, deal.season + 1] } : null),
                cost("fee_per_race", "Price", taker + " pays after every race weekend")
            ];
        case "hire":
            return [
                term("stay", "Move", "For good", "The driver does not come back"),
                term("salary", "Salary a season", c.money(num(t.salary)), taker + " pays it", { min: 0, max: MONEY_MAX, money: true })
            ];
        default:
            return [];
        }
    }

    function nudge(deal, terms, key, dir) {
        var line = lines(Object.assign({}, deal, { terms: terms }), ctxOf(null)).filter(function (l) { return l.key === key; })[0];
        if (!line || !line.edit)
            return terms;
        if (line.edit.options) {
            var all = line.edit.options;
            var at = all.indexOf(terms[key] === undefined ? null : terms[key]);
            var turned = {};
            turned[key] = all[Math.max(0, Math.min(all.length - 1, at + (dir < 0 ? -1 : 1)))];
            return Object.assign({}, terms, turned);
        }
        var step = line.edit.money ? moneyStep(terms[key]) : line.edit.step;
        var next = {};
        next[key] = Math.max(line.edit.min, Math.min(line.edit.max, num(terms[key]) + (dir < 0 ? -step : step)));
        return Object.assign({}, terms, next);
    }

    function canEdit(deal) {
        return lines(deal, ctxOf(null)).some(function (l) { return !!l.edit; });
    }

    function sameTerms(a, b) {
        var keys = Object.keys(Object.assign({}, a, b));
        return keys.every(function (k) { return (a[k] || 0) === (b[k] || 0); });
    }

    function timeLeft(deal, now) {
        if (deal.status !== "offered")
            return null;
        var end = num(deal.expires_at) ? deal.expires_at * 1000 : deal.at ? deal.at + TTL_MS : null;
        if (end === null)
            return { text: "An offer stays open for 3 days", part: null };
        var ms = end - now;
        if (ms <= 0)
            return { text: "Time is up. The offer ends when the day moves on", part: 0 };
        var hours = Math.floor(ms / 3600000);
        var text = hours >= 48 ? Math.floor(hours / 24) + " days left to answer"
            : hours >= 1 ? plural(hours, "hour", "hours") + " left to answer" : "Less than an hour left to answer";
        return { text: text, part: Math.min(1, ms / TTL_MS) };
    }

    function reasonText(outcome) {
        var o = outcome || {};
        if (Object.prototype.hasOwnProperty.call(REASONS, o.reason))
            return REASONS[o.reason];
        var text = clean(o.text);
        if (!text)
            return "The game could not make this deal.";
        text = text.charAt(0).toUpperCase() + text.slice(1);
        return /[.!?]$/.test(text) ? text : text + ".";
    }

    function startText(deal) {
        var season = deal.kind === "engine_supply" ? deal.terms.season : deal.kind === "swap" ? deal.terms.effective_season : null;
        return season ? "The room makes the change when the day moves on in season " + season + "." : "The room makes the change when the day moves on.";
    }

    function phase(deal, c, pending) {
        var other = c.name(otherOf(deal, c.me));
        if (deal.status === "draft" && pending)
            return { key: "sending", word: "Sending your offer", tone: "waiting",
                line: pending.late ? "The room hasn't confirmed it. Look in your deals before you send it again." : "Waiting for the room to confirm it." };
        if (deal.status === "offered" && pending) {
            var word = { accept: "Sending your yes", decline: "Sending your no", withdraw: "Taking it back", counter: "Sending your terms" }[pending.answer];
            return { key: "sending", word: word, tone: "waiting",
                line: pending.late ? "The room has it but hasn't confirmed it yet. You can send it again." : "Waiting for the room to confirm it." };
        }
        switch (deal.status) {
        case "draft":
            return { key: "draft", word: "Not sent yet", tone: "text", line: "The room checks the money and the seats when the day moves on." };
        case "offered":
            return mine(deal, c.me)
                ? { key: "yours", short: "Your answer", word: other + " is waiting for your answer", tone: "text", line: !available(deal.kind) ? NOT_YET : num(deal.revision) ? "They changed the terms." : null }
                : { key: "theirs", word: "Waiting for " + other, tone: "waiting", line: available(deal.kind) ? "They have your offer." : NOT_YET };
        case "ready":
            return { key: "accepted", word: "Accepted", tone: "ready", line: "Both managers said yes. " + startText(deal) };
        case "applied":
            return { key: "done", word: "Deal done", tone: "ready", line: doneText(deal, c) };
        case "declined":
            if (!deal.closer)
                return { key: "declined", word: "Declined", tone: "lost", line: "The offer was turned down or taken back. Nothing changed." };
            var closerIsMaker = (deal.closer === "me") === (deal.by === c.me);
            var who = deal.closer === "me" ? "You" : other;
            return closerIsMaker
                ? { key: "withdrawn", word: "Taken back", tone: "idle", line: who + " took the offer back. Nothing changed." }
                : { key: "declined", word: "Declined", tone: "lost", line: who + " said no. Nothing changed." };
        case "expired":
            return { key: "expired", word: "Expired", tone: "idle", line: "Nobody answered in 3 days. Nothing changed." };
        case "refused":
            return { key: "impossible", word: "No longer possible", tone: "warning", line: reasonText(deal.outcome) + " Nothing changed." };
        case "ended":
            return { key: "over", word: "Deal over", tone: "idle", line: overText(deal, c) };
        default:
            return { key: "unknown", word: "Waiting for the room", tone: "waiting", line: "The room is still working on it." };
        }
    }

    function doneText(deal, c) {
        switch (deal.kind) {
        case "loan": case "reserve_loan": case "hire": return c.driver(deal.terms.staff) + " now drives for " + c.teamName(deal.to) + ".";
        case "swap": return "Both drivers are with their new teams.";
        case "design": return c.teamName(deal.to) + " has the design.";
        case "engine_supply": return c.teamName(deal.to) + " runs the new engines.";
        default: return "The change is in the game.";
        }
    }

    function overText(deal, c) {
        if (deal.kind === "loan" || deal.kind === "reserve_loan")
            return c.driver(deal.terms.staff) + " is back at " + c.teamName(deal.from) + ".";
        return deal.kind === "engine_supply" ? "The supply ended with the season." : "It has run its time.";
    }

    function faces(deal) {
        var t = deal.terms;
        var out = {};
        out[deal.from] = deal.kind === "swap" ? t.give : num(t.staff) || null;
        out[deal.to] = deal.kind === "swap" ? t.get : null;
        return out;
    }

    function side(deal, id, c) {
        var staff = faces(deal)[id] || null;
        return { id: id, me: id === c.me, team: c.team(id), teamName: c.teamName(id), player: c.name(id),
            staff: staff, driver: staff ? c.driver(staff) : null, gives: gives(deal, id, c) };
    }

    function linkProblem(state) {
        var link = state && state.link && state.link.state;
        return link === "down" ? "The room is reconnecting." : link === "closed" ? "The room is closed." : null;
    }

    function view(deal, state, c, pending, now) {
        var p = phase(deal, c, pending);
        var waits = !pending || !!pending.late;
        return {
            id: deal.id, kind: KINDS[deal.kind] || "Deal", subject: subject(deal, c), lines: lines(deal, c), phase: p,
            left: side(deal, c.me, c), right: side(deal, otherOf(deal, c.me), c),
            time: pending ? null : timeLeft(deal, now), note: deal.status === "offered" ? clean(deal.note) : "",
            closed: !isOpen(deal), result: p.key !== "yours" && p.key !== "theirs" && p.key !== "sending" && p.key !== "draft",
            can: {
                accept: deal.status === "offered" && deal.by !== c.me && waits && available(deal.kind),
                decline: deal.status === "offered" && deal.by !== c.me && waits,
                counter: deal.status === "offered" && deal.by !== c.me && waits && available(deal.kind) && canEdit(deal),
                withdraw: deal.status === "offered" && deal.by === c.me && waits
            },
            why: linkProblem(state)
        };
    }

    function pendingGone(pending, deal) {
        return !deal || deal.status !== "offered" || num(deal.revision) !== pending.revision;
    }

    // What the hub's line says: an offer to answer first, then a result nobody has looked at, then what is still open.
    function headline(deals, me, news, c, canStart) {
        var asks = deals.filter(function (d) { return mine(d, me); });
        if (asks.length) {
            var d = asks[0];
            return { key: "ask-" + d.id + "-" + num(d.revision), id: asks.length > 1 ? null : d.id, team: c.team(otherOf(d, me)), tone: null,
                over: asks.length > 1 ? asks.length + " offers to answer" : c.name(otherOf(d, me)) + (num(d.revision) ? " has new terms" : " has an offer"),
                title: asks.length > 1 ? "Deals" : KINDS[d.kind] || "Deal", loud: true };
        }
        var fresh = deals.filter(function (x) { return news[x.id] && x.status !== "offered"; })[0];
        if (fresh) {
            var p = phase(fresh, c, null);
            return { key: "news-" + fresh.id + "-" + p.key, id: fresh.id, team: c.team(otherOf(fresh, me)), tone: p.tone,
                over: (KINDS[fresh.kind] || "Deal") + " with " + c.name(otherOf(fresh, me)), title: p.word, loud: true };
        }
        var open = deals.filter(isOpen);
        if (!open.length)
            return canStart ? { key: "make", id: null, team: null, tone: null, over: "Deals", title: "Make an offer", loud: false } : null;
        return { key: "open", id: open.length > 1 ? null : open[0].id, team: null, tone: null, over: "Deals",
            title: open.length + " open", loud: false };
    }

    // Deals whose standing changed since the last look, without the ones this player closed.
    function changes(before, deals) {
        var out = [];
        deals.forEach(function (d) {
            var was = before[d.id];
            if (was && was !== d.status && d.status !== "offered" && d.closer !== "me")
                out.push(d.id);
        });
        return out;
    }

    function standing(deals) {
        var out = {};
        deals.forEach(function (d) { out[d.id] = d.status; });
        return out;
    }

    function pick(state) {
        var live = liveOf(state);
        if (!live)
            return null;
        var room = state.room;
        return [live.me, live.deals, live.members, state.link && state.link.state, room.team_names, room.members, room.open_seats, live.hire_on, live.day && live.day.date,
            list(state.topics || live.topics).filter(function (t) { return t && String(t.topic).indexOf("deals.") === 0; })];
    }

    var opener = null;

    function mount(std, store, act) {
        // What it asks of the game draws the whole career page, so only that page may have it.
        if (!std.screen || std.screen.view !== "TeamManagement")
            return function () { };
        var h = Kit.h;
        var cls = Kit.cls;
        var mounted = true;
        var release = Kit.use ? Kit.use(std) : function () { };
        var game = {};
        var ui = { open: false, id: null, edit: null, ask: null, asking: false, asked: null, page: 0, error: null, make: null };
        var screen = null;
        var pages = [];
        var doors = [];
        var told = {};
        var outbox = null;
        var unsent = null;
        var follows = {};
        var following = false;
        var soon = false;
        var pending = {};
        var closers = {};
        var sentAt = {};
        var news = {};
        var seen = null;
        var refs = {};
        var elements = [];
        var line = null;
        var table = null;
        var clock = null;
        var timers = [];

        function peekGame(name, path, key) {
            if (!std.game || typeof std.game.require !== "function")
                return;
            std.game.require(path).then(function (m) {
                if (!mounted)
                    return;
                game[name] = m && key ? m[key] || null : m || null;
                redraw();
            }, function () { game[name] = null; });
        }

        function driverName(staff) {
            var data = std.game && std.game.data;
            var name = data && staff ? data.get(["Staff", String(staff)], "fullName", "") : "";
            return typeof name === "string" ? name : "";
        }

        // One value of the game's own data, kept up to date while the offer is being made.
        function follow(kind, at, prop) {
            var data = std.game && std.game.data;
            var key = at.join("/") + ":" + (prop || "");
            if (follows[key])
                return follows[key].value;
            var it = follows[key] = { value: undefined, handle: null };
            if (!data || typeof data[kind] !== "function")
                return undefined;
            var got = function (value) {
                if (it.value === value)
                    return;
                it.value = value;
                if (following || soon || !mounted)
                    return;
                soon = true;
                later(0, function () { soon = false; redrawTable(); });
            };
            following = true;
            try {
                it.handle = kind === "watch" ? data.watch(at, prop, got) : data.watchChildren(at, got);
            }
            finally {
                following = false;
            }
            return it.value;
        }

        function unfollow() {
            Object.keys(follows).forEach(function (key) {
                var handle = follows[key].handle;
                if (handle && typeof handle.remove === "function")
                    handle.remove();
            });
            follows = {};
        }

        function rosterOf(team) {
            var at = ["Teams", "TeamsList", String(team)];
            var out = [];
            var seats = [["driver1ID", "Race driver"], ["driver2ID", "Race driver"], ["reserveDriverID", "Reserve driver"]];
            seats.forEach(function (seat, i) {
                var id = follow("watch", at, seat[0]);
                if (typeof id !== "number" || id <= 0)
                    return;
                var who = ["Staff", String(id)];
                var name = follow("watch", who, "fullName");
                out.push({ staff: id, race: i < 2, seat: seat[1], name: (typeof name === "string" && clean(name)) || seat[1],
                    retired: follow("watch", who, "retired"), licence: follow("watch", who, "hasSuperLicense") });
            });
            var reserve = follow("watch", at, "reserveDriverID");
            out.reserve = typeof reserve === "number" ? reserve > 0 : undefined;
            return out;
        }

        function designs() {
            var out = [];
            AERO_PARTS.forEach(function (type) {
                var at = ["Parts", "Types", type, "Designs"];
                list(follow("watchChildren", at)).forEach(function (id) {
                    var one = at.concat(String(id));
                    var name = follow("watch", one, "name");
                    var number = Number(id);
                    if (number > 0)
                        out.push({ design: number, name: words(name) || "Part design " + number, done: follow("watch", one, "designed"),
                            now: follow("watch", one, "validThisSeason"), next: follow("watch", one, "validNextSeason") });
                });
            });
            return out.sort(function (a, b) { return b.design - a.design; });
        }

        function words(text) {
            var t = typeof text === "string" && game.words && text.indexOf("[") >= 0 ? game.words.translate(text) : text;
            return typeof t === "string" && t.charAt(0) !== "[" ? clean(t) : "";
        }

        function money(value) {
            if (!game.format || !game.words)
                return null;
            var text = game.words.translate(game.format.currency(Math.abs(Math.round(value))));
            return text && text.charAt(0) !== "[" ? text : null;
        }

        function ctx() {
            return ctxOf(store.get(), { driver: driverName, money: money });
        }

        function deals() {
            return book(store.get()).map(function (d) {
                var more = {};
                if (!d.closer && closers[d.id])
                    more.closer = closers[d.id];
                if (!d.at && sentAt[d.id] && sentAt[d.id].revision === num(d.revision))
                    more.at = sentAt[d.id].at;
                return Object.assign(d, more);
            });
        }

        function find(id) {
            return deals().filter(function (d) { return String(d.id) === String(id); })[0] || null;
        }

        // A ref that plays its entrance once per key, however often the screen is drawn again.
        function once(key, kind, opts) {
            var last = null;
            if (!refs[key])
                refs[key] = function (el) {
                    if (!el || last === el)
                        return;
                    last = el;
                    elements.push(el);
                    Motion.enter(el, kind, opts);
                };
            return refs[key];
        }

        function still() {
            elements.forEach(function (el) { Motion.stop(el); });
            elements = [];
            refs = {};
        }

        function later(ms, fn) {
            var t = std.after(ms, function () {
                timers = timers.filter(function (x) { return x !== t; });
                if (mounted)
                    fn();
            });
            timers.push(t);
        }

        function send(answer, deal, terms) {
            if ((answer === "accept" || answer === "counter") && !available(deal.kind)) {
                ui.error = { id: deal.id, text: NOT_YET };
                redraw();
                return;
            }
            var revision = num(deal.revision);
            var mark = { id: deal.id, answer: answer, revision: revision, late: false };
            pending[deal.id] = mark;
            if (answer === "decline" || answer === "withdraw")
                closers[deal.id] = "me";
            ui.error = null;
            ui.edit = null;
            redraw();
            var body = { id: deal.id };
            if (terms)
                body.terms = terms;
            var topic = "deals." + (answer === "withdraw" ? "decline" : answer);
            var fail = function (reason) {
                if (!mounted || pending[deal.id] !== mark)
                    return;
                delete pending[deal.id];
                delete closers[deal.id];
                ui.error = { id: deal.id, text: clean(reason) || "The room refused it." };
                redraw();
            };
            var asked;
            try {
                asked = Promise.resolve(act.topic({ topic: topic, body: body }));
            }
            catch (e) {
                asked = Promise.reject(e);
            }
            asked.then(function (r) {
                if (!mounted)
                    return;
                if (!r || !r.ok) {
                    fail(r && r.reason);
                    return;
                }
                if (answer === "counter")
                    sentAt[deal.id] = { at: Date.now(), revision: revision + 1 };
                update();
                later(LATE_MS, function () {
                    if (pending[deal.id] !== mark)
                        return;
                    mark.late = true;
                    redraw();
                });
            }, function (e) { fail(e && e.message); });
        }

        function current() {
            var me = ui.make && ctx().me;
            return ui.make ? (ui.make.terms ? draftOf(ui.make, me, seasonOf(store.get())) : null) : find(ui.id);
        }

        function step(name, more) {
            still();
            ui.page = 0;
            ui.error = null;
            ui.make = Object.assign({}, ui.make, more, { step: name });
            ui.edit = name === "terms" ? Object.assign({}, ui.make.terms) : null;
            redraw();
        }

        function start() {
            if ((outbox && !outbox.late) || startProblem(store.get(), deals()))
                return;
            ui.make = { side: "give" };
            step("who");
        }

        function toTerms(more) {
            var make = Object.assign({}, ui.make, more);
            step("terms", Object.assign({}, more, { terms: firstTerms(make, seasonOf(store.get())) }));
        }

        function offer() {
            var state = store.get();
            var draft = current();
            var why = startProblem(state, deals()) || partners(state).filter(function (p) { return p.id === ui.make.who; }).map(function (p) { return p.why; })[0];
            if (!draft || (outbox && !outbox.late))
                return;
            if (why) {
                ui.error = { id: "draft", text: why };
                redraw();
                return;
            }
            var known = {};
            deals().forEach(function (d) { known[d.id] = true; });
            var sent = outbox = { ref: Date.now(), known: known, draft: draft, make: ui.make, late: false };
            unsent = null;
            ui.error = null;
            redraw();
            var asked;
            try {
                asked = Promise.resolve(act.topic({ topic: "deals.offer", body: offerBody(ui.make, sent.ref) }));
            }
            catch (e) {
                asked = Promise.reject(e);
            }
            asked.then(function (r) {
                if (!mounted || outbox !== sent)
                    return;
                if (!r || !r.ok) {
                    notSent(refusedText(r && r.reason));
                    return;
                }
                update();
                later(LATE_MS, function () {
                    if (outbox !== sent)
                        return;
                    sent.late = true;
                    redraw();
                });
            }, function (e) { if (mounted && outbox === sent) notSent(refusedText(e && e.message)); });
        }

        function notSent(text) {
            var sent = outbox;
            outbox = null;
            if (ui.open && ui.make === sent.make)
                ui.error = { id: "draft", text: text };
            else {
                unsent = { make: sent.make, text: text };
                if (screen)
                    toast({ over: "Offer to " + nameOf(store.get(), sent.make.who), title: "Not sent", tone: "lost" });
            }
            redraw();
        }

        // The room refused something this player sent.
        function onNotice(n, info) {
            var no = info && info.old ? null : refusal(n);
            if (!no || !mounted)
                return;
            if (no.topic === "deals.offer") {
                if (outbox)
                    notSent(no.text);
                return;
            }
            var hits = Object.keys(pending).filter(function (id) {
                return "deals." + (pending[id].answer === "withdraw" ? "decline" : pending[id].answer) === no.topic;
            });
            if (hits.length !== 1)
                return;
            var gone = pending[hits[0]];
            delete pending[hits[0]];
            delete closers[hits[0]];
            if (gone.answer === "counter")
                delete sentAt[hits[0]];
            ui.error = { id: gone.id, text: no.text };
            redraw();
        }

        function ask(answer, deal) {
            ui.ask = { answer: answer, id: deal.id, revision: num(deal.revision), kind: KINDS[deal.kind] || "Deal", terms: ui.edit };
            ui.asking = true;
            ui.asked = answer === "counter" ? "send" : answer;
            redraw();
        }

        // The game's dialog goes by itself after 0.4 s. It holds every button until then, so it is taken out if it ever stays.
        function answered() {
            var a = ui.ask;
            ui.asking = false;
            later(DIALOG_MS, function () {
                if (ui.ask !== a || ui.asking)
                    return;
                ui.ask = null;
                redraw();
            });
        }

        function confirm() {
            var a = ui.ask;
            if (!ui.asking || !a)
                return;
            answered();
            ui.asked = null;
            var deal = find(a.id);
            if (!deal || pendingGone(a, deal))
                redraw();
            else
                send(a.answer, deal, a.answer === "counter" ? a.terms : null);
        }

        function cancel() {
            if (!ui.asking)
                return;
            answered();
            redraw();
        }

        function show(id) {
            still();
            ui.open = true;
            ui.id = id === undefined ? null : id;
            ui.asked = null;
            ui.edit = null;
            ui.error = null;
            ui.page = 0;
            ui.make = null;
            unfollow();
            if (ui.id !== null)
                delete news[ui.id];
            if (screen)
                screen.go();
            else if (!table)
                table = std.ui.mount("hub", Table, {}, { live: false });
            if (!clock)
                clock = std.every(CLOCK_MS, redrawTable);
            redraw();
        }

        function hide() {
            if (!ui.open)
                return;
            ui.open = false;
            ui.asking = false;
            ui.ask = null;
            ui.edit = null;
            ui.make = null;
            unfollow();
            still();
            if (clock)
                clock.remove();
            clock = null;
            var t = table;
            table = null;
            if (t)
                t.remove();
            if (screen)
                screen.leave();
            redraw();
        }

        function back() {
            var make = ui.make;
            if (make) {
                if (make.step === "who" || (outbox && outbox.make === make))
                    show(null);
                else
                    step({ kind: "who", what: "kind", terms: "what", look: "terms" }[make.step], make.step === "terms" ? { terms: null } : null);
            }
            else if (ui.edit) {
                ui.edit = null;
                redraw();
            }
            else if (ui.id !== null)
                show(null);
            else
                hide();
        }

        function onInput(e) {
            if (!e || !e.button || !e.button.isPressed() || !game.inputs || e.inputName !== game.inputs.Cancel)
                return false;
            back();
            return true;
        }

        function onPage() {
            return typeof document === "undefined" || !!document.querySelector(".mp-deals-root");
        }

        // The page can be redrawn into the game's layer (it is back at once), the layer can fail to draw (then it is
        // drawn without one), or the hub is gone (then the table closes).
        function rootRef(el) {
            if (el || screen || !ui.open || !mounted)
                return;
            later(0, function () {
                if (!ui.open || onPage())
                    return;
                game.ModalLayer = null;
                redrawTable();
                later(100, function () { if (ui.open && !onPage()) hide(); });
            });
        }

        function redrawTable() {
            if (table)
                table.update({ n: Date.now() });
            pages.forEach(function (p) { p.forceUpdate(); });
        }

        function redraw() {
            if (!mounted)
                return;
            redrawTable();
            var waiting = function (d) { return !pending[d.id] || pending[d.id].late; };
            var state = store.get();
            doors.forEach(function (draw) { draw(); });
            if (screen)
                announce(deals().filter(waiting), ctx());
            var head = ui.open || screen ? null : unsent
                ? { key: "unsent", unsent: true, team: teamOf(state, unsent.make.who), tone: "lost", over: "Offer to " + nameOf(state, unsent.make.who), title: "Not sent", loud: true }
                : headline(deals().filter(waiting), ctx().me, news, ctx(), !startProblem(state, []) && partners(state).some(function (p) { return !p.why; }));
            if (head && !line)
                line = std.ui.mount("hub.bottom-right", Line, { head: head }, { live: false });
            else if (head)
                line.update({ head: head });
            else if (line) {
                line.remove();
                line = null;
            }
        }

        function reopen() {
            var was = unsent;
            unsent = null;
            show(null);
            ui.make = was.make;
            ui.error = { id: "draft", text: was.text };
            redraw();
        }

        function update() {
            var id = outbox ? confirmed(store.get(), outbox) : null;
            if (id !== null) {
                var watching = ui.open && ui.make === outbox.make;
                sentAt[id] = { at: Date.now(), revision: 0 };
                outbox = null;
                if (watching && find(id))
                    show(id);
                else if (watching)
                    show(null);
            }
            var now = deals();
            Object.keys(pending).forEach(function (id) {
                if (pendingGone(pending[id], find(id)))
                    delete pending[id];
            });
            if (seen)
                changes(seen, now).forEach(function (id) {
                    if (!ui.open || String(ui.id) !== String(id))
                        news[id] = true;
                });
            seen = standing(now);
            if (ui.asking && (!find(ui.ask.id) || pendingGone(ui.ask, find(ui.ask.id))))
                answered();
            if (ui.edit && !ui.make && (!find(ui.id) || !mine(find(ui.id), ctx().me)))
                ui.edit = null;
            redraw();
        }

        function Line(props) {
            var head = props.head;
            if (!head)
                return null;
            return h("div", { key: head.key, className: cls("mp-deals-line", !head.loud && "mp-deals-line-quiet"),
                ref: once("line-" + head.key, head.loud ? "right" : "fade"), onClick: function () { if (head.unsent) reopen(); else show(head.id); } },
                head.loud ? h("div", { className: "mp-deals-line-edge", style: { backgroundColor: Kit.teamVar(head.team) } }) : null,
                h("div", { className: "mp-deals-line-over" }, head.over),
                h("div", { className: cls("mp-deals-line-title", head.tone && "mp-tone-" + head.tone) }, head.title));
        }

        // The game translates the texts of its own components, so plain text goes in as a literal.
        function literal(text) {
            return Kit.model && Kit.model.gameText ? Kit.model.gameText(text) : text;
        }

        function Head(props) {
            var crumbs = props.crumbs.map(function (label, i) {
                return i < props.crumbs.length - 1 ? { label: label, onSelect: function () { show(null); } } : { label: label };
            });
            if (game.Header)
                return h(game.Header, { breadcrumbs: crumbs, alwaysShowBackButton: true, onBack: back });
            return h("div", { className: "mp-deals-top" }, h(Kit.Title, { size: "m" }, props.crumbs[props.crumbs.length - 1]),
                h(Kit.Button, { label: props.back, focus: true, onSelect: back }));
        }

        function fact(label, value) {
            return value ? h(Kit.Value, { key: label, label: label, value: value }) : null;
        }

        function staffWord(staff, key) {
            var data = std.game && std.game.data;
            var v = data ? data.get(["Staff", String(staff)], key, "") : "";
            return typeof v === "string" ? v : "";
        }

        function driverTile(staff, team, name) {
            var last = staffWord(staff, "lastName");
            if (!game.StaffTile || !game.CharacterImage)
                return h("div", { key: "tile", className: "mp-deals-tile" }, h(Kit.TeamMark, { team: team, size: "xl" }), h(Kit.Title, { size: "l" }, name));
            return h(game.StaffTile, {
                key: "tile-" + staff, rootClassName: "TeamManagementStandingsDriver_tile", modifiers: "lighterShadow", focused: false, teamID: team,
                label: last ? staffWord(staff, "firstName") : "", subLabel: last || literal(name)
            }, h(game.CharacterImage, { staffId: staff, rootClassName: "TeamManagementStandingsDriver_portrait", modifiers: "lighterShadow Standings" }));
        }

        function teamTile(team) {
            if (!game.TeamLogoBig)
                return h("div", { key: "tile", className: "mp-deals-tile" }, h(Kit.TeamMark, { team: team, size: "full" }));
            return h("div", { key: "tile-" + team, className: "TeamManagementStandingsTeam_logoTile" },
                h("div", { className: "TeamManagementStandingsTeam_outline" }),
                h(game.TeamLogoBig, { rootClassName: "TeamManagementStandingsTeam_teamBadge standingsInfoTile", team: team }));
        }

        // The panel at the right: the driver this is about, or the team whose engines or design it is.
        function dealAside(deal, c) {
            var from = c.teamName(deal.from);
            var to = c.teamName(deal.to);
            var t = deal.terms;
            if (deal.kind === "swap")
                return [[t.give, deal.from, from, to], [t.get, deal.to, to, from]].map(function (x) {
                    return h(Kit.InfoPanel, { key: "driver-" + x[0], className: "mp-deals-info", modifiers: "wider" },
                        h(Kit.Driver, { staff: x[0], team: c.team(x[1]), name: c.driver(x[0]), note: x[2] }),
                        fact("Drives for", x[2]), fact("Goes to", x[3]));
                });
            var staff = num(t.staff);
            return h(Kit.InfoPanel, { key: "aside", className: "mp-deals-info", modifiers: "wider" },
                staff ? driverTile(staff, c.team(deal.from), c.driver(staff)) : teamTile(c.team(deal.from)),
                h("div", { key: "facts", className: "mp-deals-facts" },
                    h(Kit.SubTitle, { text: KINDS[deal.kind] || "Deal" }),
                    fact(staff ? "Drives for" : "From", from),
                    fact(staff ? "Goes to" : "For", to),
                    deal.kind === "loan" || deal.kind === "reserve_loan" ? fact("Comes back", "After " + plural(num(t.weeks) || 1, "race weekend", "race weekends")) : null,
                    deal.kind === "hire" ? fact("Comes back", "No") : null));
        }

        function teamAside(id, c) {
            return h(Kit.InfoPanel, { key: "aside", className: "mp-deals-info", modifiers: "wider" }, teamTile(c.team(id)),
                h("div", { key: "facts", className: "mp-deals-facts" }, h(Kit.SubTitle, { text: c.teamName(id) }), fact("Manager", c.name(id))));
        }

        function Frame(props) {
            return h("div", { className: "mp-deals" },
                h(Head, { key: "header", crumbs: props.crumbs, back: props.back }),
                h("div", { key: "content", className: "mp-deals-content" },
                    h("div", { key: "main", className: "mp-deals-main" }, props.panel),
                    h("div", { key: "aside", className: "mp-deals-aside" }, props.aside)),
                h("div", { key: "actions", className: "mp-deals-actions" },
                    props.error ? h("div", { key: "error", className: "mp-deals-error" }, h(Kit.Text, { size: "m", tone: "warning" }, props.error)) : null,
                    props.buttons.filter(Boolean).map(function (b, i, all) {
                        // After a question that was cancelled, the button that asked it.
                        var asked = all.some(function (x) { return x.key === ui.asked; });
                        return h("div", { key: b.key, className: "mp-deals-button" }, h(Kit.Button, {
                            size: "l", modifiers: "floating", label: b.label, onSelect: b.go, disabled: !!b.off, focus: true, defaultFocus: asked ? b.key === ui.asked : !i && !props.rowsFirst
                        }));
                    })));
        }

        function sideRow(s) {
            return { id: s.id, mine: s.me, cells: { who: h(Kit.PlayerName, { name: s.player, me: s.me, size: "s" }), team: s.team, gives: s.gives || "Nothing" } };
        }

        function termRow(t, deal) {
            var edit = !!ui.edit && !!t.edit;
            var changed = !!ui.edit && !ui.make && (ui.edit[t.key] || 0) !== (deal.terms[t.key] || 0);
            var turned = function (dir) { return nudge(current(), ui.edit, t.key, dir); };
            var turn = function (dir) {
                if (!current() || !ui.edit)
                    return;
                ui.edit = turned(dir);
                redraw();
            };
            var value = h("div", { key: "value", className: "mp-deals-value" }, t.value);
            var control = t.value;
            if (edit && game.RowStepper)
                control = h(game.RowStepper, { key: "stepper", rootClassName: "mp-deals-stepper", label: "", modifiers: "compact", modal: false, focusable: true, value: 0, step: 1,
                    min: sameTerms(turned(-1), ui.edit) ? 0 : -1, max: sameTerms(turned(1), ui.edit) ? 0 : 1,
                    formatter: function () { return t.value; }, onChange: function (v) { if (v) turn(v); } });
            else if (edit)
                control = [
                    h(Kit.Button, { key: "less", label: t.edit.options ? "Sooner" : "Less", focus: true, onSelect: function () { turn(-1); } }), value,
                    h(Kit.Button, { key: "more", label: t.edit.options ? "Later" : "More", focus: true, onSelect: function () { turn(1); } })
                ];
            return { id: t.key, tones: { value: changed ? "live" : null }, cells: { term: t.label, note: t.note || " ", value: control } };
        }

        var RESULT_MOTION = { accepted: "order-confirmed", done: "all-ready", declined: "order-refused", impossible: "order-refused" };

        function status(v) {
            var stage = v.id + "-" + v.phase.key + "-" + num(v.revision);
            var asks = ui.asking && !game.Dialog;
            return h("div", { key: "status-" + stage, className: "mp-deals-status", ref: once("status-" + stage, v.result ? RESULT_MOTION[v.phase.key] || "fade" : "fade") },
                h("div", { className: "mp-deals-status-word" },
                    h(Kit.Title, { size: "m", tone: asks ? null : v.phase.tone, sub: asks ? null : v.phase.line }, asks ? questionText(ui.ask).title : v.phase.word)),
                v.time ? h("div", { className: "mp-deals-time" },
                    h(Kit.Text, { size: "m" }, v.time.text),
                    v.time.part === null ? null : h(Kit.Rule, { strong: true, value: v.time.part, tone: v.time.part < 0.34 ? "warning" : "text" })) : null);
        }

        function dealButtons(v, deal) {
            var out = [];
            var add = function (key, label, go) { out.push({ key: key, label: label, go: go, off: !!v.why }); };
            if (ui.make) {
                var sending = outbox && outbox.make === ui.make;
                if (ui.edit)
                    add("look", "Look it over", function () { step("look", { terms: ui.edit }); });
                else if (!sending || outbox.late)
                    add("offer", "Send this offer", offer);
                if (!ui.edit && !sending) {
                    add("counter", "Change the terms", function () { step("terms"); });
                    out.push({ key: "drop", label: "Drop it", go: function () { show(null); } });
                }
            }
            else if (ui.asking && !game.Dialog) {
                add("yes", "Confirm", confirm);
                add("no", "Cancel", cancel);
            }
            else if (ui.edit) {
                if (!sameTerms(ui.edit, deal.terms))
                    add("send", "Send these terms", function () { ask("counter", deal); });
                out.push({ key: "keep", label: "Keep their terms", go: back });
            }
            else {
                if (v.can.accept)
                    add("accept", "Accept", function () { ask("accept", deal); });
                if (v.can.counter)
                    add("counter", "Change the terms", function () { ui.edit = Object.assign({}, deal.terms); redraw(); });
                if (v.can.decline)
                    add("decline", "Decline", function () { ask("decline", deal); });
                if (v.can.withdraw)
                    add("withdraw", "Take it back", function () { ask("withdraw", deal); });
            }
            return out;
        }

        function drawDeal() {
            var c = ctx();
            var deal = current();
            if (!deal)
                return h(Frame, { key: "gone", crumbs: ["Deals", "Deal gone"], back: "All deals", buttons: [], aside: null,
                    panel: h(Kit.Panel, { title: "Deal gone", sub: "The room no longer has it", className: "mp-deals-panel" }) });
            var shown = ui.edit ? Object.assign({}, deal, { terms: ui.edit }) : deal;
            var v = view(shown, store.get(), c, ui.make ? (outbox && outbox.make === ui.make ? outbox : null) : pending[deal.id], Date.now());
            v.revision = deal.revision;
            var other = otherOf(deal, c.me);
            var error = ui.error && ui.error.id === deal.id ? ui.error.text : null;
            var title = v.kind + (ui.make ? " for " : " with ") + c.name(other);
            return h(Frame, {
                key: "deal-" + v.id + (ui.edit ? "-edit" : ""), crumbs: ["Deals", ui.edit ? "Terms" : v.kind], back: ui.edit || (ui.make && !(outbox && outbox.make === ui.make)) ? "Back" : "All deals",
                error: error || v.why, buttons: dealButtons(v, deal), aside: dealAside(shown, c),
                panel: h(Kit.Panel, { title: title, sub: v.subject.title, end: h(Kit.TeamMark, { team: c.team(other), size: "l" }), focus: true, className: "mp-deals-panel" },
                    ui.make && ui.edit ? null : status(v),
                    v.note ? h("div", { key: "note", className: "mp-deals-note" }, h(Kit.Text, { size: "m" }, c.name(deal.by) + ": " + v.note)) : null,
                    h(Kit.Table, { key: "sides", className: "mp-deals-table", rows: [sideRow(v.left), sideRow(v.right)], columns: [
                        { id: "who", label: "Manager", width: "width4" }, { id: "team", label: "Team", width: "width4", team: true }, { id: "gives", label: "Gives", width: "flex" }] }),
                    h(Kit.Table, { key: "terms", className: "mp-deals-table", rows: v.lines.map(function (t) { return termRow(t, deal); }), focus: true, columns: [
                        { id: "term", label: "Terms", width: "width4" }, { id: "note", label: "", width: "flex", dim: true }, { id: "value", label: ui.edit ? "Your terms" : "", width: "width6", strong: !ui.edit }] }))
            });
        }

        // One table over several pages. A row that can't be picked says why.
        function rowsTable(rows, empty, labels) {
            var pages = Math.max(1, Math.ceil(rows.length / PER_PAGE));
            var page = Math.min(ui.page, pages - 1);
            var part = rows.slice(page * PER_PAGE, (page + 1) * PER_PAGE);
            if (!rows.length)
                return h("div", { key: "none", className: "mp-deals-none" }, h(Kit.Text, { size: "m", dim: true }, empty));
            var columns = [{ id: "what", label: labels[0], width: "flex" }, { id: "team", label: "Team", width: "width4", team: true }, { id: "note", label: labels[1], width: "flex", dim: true }];
            if (labels[2])
                columns.push({ id: "state", label: labels[2], width: "width4" });
            var lead = part.filter(function (r) { return !r.why; })[0];
            return h(Kit.Table, { key: "rows", className: "mp-deals-table", focus: true, columns: columns.filter(function (x) { return x.id !== "team" || rows[0].team; }), rows: part.map(function (r) {
                return { id: r.key, disabled: !!r.why, selected: !!r.on, mine: !!r.mine, defaultFocus: r === lead, onSelect: r.why ? undefined : r.go,
                    tones: { state: r.tone }, cells: { what: r.title, team: r.team, note: r.why || r.note, state: r.stateText } };
            }) });
        }

        function pager(rows) {
            var turn = function (dir) { return function () { ui.page += dir; redraw(); }; };
            return [
                ui.page > 0 ? { key: "newer", label: "Previous", go: turn(-1) } : null,
                (ui.page + 1) * PER_PAGE < rows.length ? { key: "older", label: "Next", go: turn(1) } : null
            ];
        }

        function whatRows(make, c) {
            var state = store.get();
            var all = deals();
            if (make.kind === "engine_supply")
                return [
                    { key: "give", team: c.team(c.me), title: "Your engines", note: c.teamName(c.me) + " supplies " + c.teamName(make.who), go: function () { toTerms({ side: "give" }); } },
                    { key: "get", team: c.team(make.who), title: c.name(make.who) + "'s engines", note: c.teamName(make.who) + " supplies " + c.teamName(c.me), go: function () { toTerms({ side: "get" }); } }
                ];
            if (make.kind === "design")
                return designs().map(function (d) {
                    return { key: "d" + d.design, team: c.team(c.me), title: d.name, note: "Your team keeps its own", why: designProblem(d),
                        go: function () { toTerms({ side: "give", design: d.design, name: d.name }); } };
                });
            var side = function (id, way) {
                var roster = rosterOf(teamOf(state, id));
                return roster.map(function (d) {
                    var field = way === "give" ? "give" : "get";
                    return { key: "s" + d.staff, team: c.team(id), title: d.name, note: d.seat, why: driverProblem(make.kind, d, roster, all),
                        on: make.kind === "swap" && make[field] === d.staff,
                        go: function () {
                            var more = {};
                            if (make.kind === "swap") {
                                more[field] = d.staff;
                                ui.make = Object.assign({}, ui.make, more);
                                redraw();
                                return;
                            }
                            var pay = make.kind === "hire" ? follow("watch", ["Staff", String(d.staff), "Contracts", "CurrentContract"], "annualSalary") : 0;
                            toTerms({ side: way, staff: d.staff, salary: num(pay) });
                        } };
                });
            };
            return side(c.me, "give").concat(side(make.who, "get"));
        }

        function drawMaker() {
            var make = ui.make;
            var c = ctx();
            var state = store.get();
            var name = make.who ? c.name(make.who) : "";
            var title = "Make an offer";
            var sub = "Which player?";
            var empty = "Nobody else is in this room.";
            var rows;
            if (make.step === "who")
                rows = partners(state).map(function (p) {
                    return { key: p.id, team: p.team, title: p.name, note: p.teamName, why: p.why, go: function () { step("kind", { who: p.id }); } };
                });
            else if (make.step === "kind") {
                title = "Offer to " + name;
                sub = "What kind of deal?";
                rows = offerKinds(state).map(function (k) {
                    return { key: k.kind, title: k.title, note: k.note, why: k.why, go: function () {
                        step("what", { kind: k.kind, side: "give", staff: null, give: null, get: null, design: null, name: null });
                    } };
                });
            }
            else {
                title = KINDS[make.kind] + " with " + name;
                sub = { swap: "One driver on each side", design: "Which of your parts?", engine_supply: "Whose engines?", hire: "Who changes teams?" }[make.kind] || "Who goes on loan?";
                empty = make.kind === "design" ? "No designs to show. Open the car pages of the game once, then come back." : "The game hasn't named the drivers yet.";
                rows = whatRows(make, c);
            }
            return h(Frame, {
                key: "make-" + make.step + "-" + ui.page, crumbs: ["Deals", "Make an offer"], back: "Back", rowsFirst: true, error: linkProblem(state),
                buttons: [make.step === "what" && make.kind === "swap" ? { key: "next", label: "Set the terms", go: function () { toTerms(null); }, off: !make.give || !make.get } : null].concat(pager(rows)),
                aside: make.who || c.me ? teamAside(make.who || c.me, c) : null,
                panel: h(Kit.Panel, { title: title, sub: sub, focus: true, className: "mp-deals-panel" }, rowsTable(rows, empty, [{ who: "Manager", kind: "Deal" }[make.step] || { design: "Design", engine_supply: "Engines" }[make.kind] || "Driver", ""]),
                    make.kind === "design" && make.step === "what" ? h("div", { key: "theirs", className: "mp-deals-none" }, h(Kit.Text, { size: "s", dim: true }, "Your game doesn't know " + name + "'s designs. Ask " + name + " to offer you one.")) : null)
            });
        }

        function drawList() {
            var c = ctx();
            var all = deals();
            var open = all.filter(isOpen).sort(function (a, b) { return (mine(b, c.me) ? 1 : 0) - (mine(a, c.me) ? 1 : 0); });
            var past = all.filter(function (d) { return !isOpen(d); });
            var rows = open.concat(past).map(function (d) {
                var p = phase(d, c, pending[d.id]);
                return { key: "deal-" + d.id, mine: mine(d, c.me), team: c.team(otherOf(d, c.me)), title: subject(d, c).title,
                    note: listNote(d, c), tone: p.tone === "text" ? "live" : p.tone, stateText: p.short || p.word, go: function () { show(d.id); } };
            });
            var why = outbox && !outbox.late ? "Your last offer is still on its way." : startProblem(store.get(), all);
            return h(Frame, {
                key: "list-" + ui.page, crumbs: ["Deals"], back: "Close", error: unsent ? unsent.text : why, rowsFirst: rows.length > 0,
                buttons: [{ key: "make", label: "Make an offer", go: start, off: !!why }, unsent ? { key: "unsent", label: "Open the unsent offer", go: reopen } : null].concat(pager(rows)),
                aside: c.me ? teamAside(c.me, c) : null,
                panel: h(Kit.Panel, { title: "Deals", sub: open.length + " open, " + past.length + " past", focus: true, className: "mp-deals-panel" }, rowsTable(rows, "No deals yet.", ["Deal", "", "State"]))
            });
        }

        function drawQuestion() {
            var a = ui.ask;
            if (!game.Dialog || !a)
                return null;
            var q = questionText(a);
            return h(game.Dialog.ModalHorizontalDialogBox, {
                key: "ask", showDialog: ui.asking, title: q.title, description: q.text, modifiers: "noSubtitle", status: q.good ? DIALOG_GOOD : DIALOG_BAD,
                defaultButtons: game.Dialog.DefaultDialogButtons.ConfirmCancel, onDefaultOK: confirm, onDefaultCancel: cancel,
                onCloseAnimationFinished: function () { if (!ui.asking) { ui.ask = null; redraw(); } }
            });
        }

        // The pages are called, not used as components: the game's Preact skips a component whose props are the same as before.
        function drawPage() {
            return h("div", { key: "page", className: cls("mp-deals-root", !screen && "mp-deals-over"), ref: rootRef },
                ui.make && !ui.make.terms ? drawMaker() : ui.make || ui.id !== null ? drawDeal() : drawList());
        }

        // Only where the game's own screens can't be joined: over the hub instead of as one of its screens.
        function Table() {
            // The same outer element in every state: the mount is taken down by its first one.
            if (!ui.open)
                return h("div", { className: "mp-deals-holder" });
            var body = game.FDiv ? h(game.FDiv, { focusModulePriority: MODAL_FOCUS, handleInput: onInput, rootClassName: "mp-deals-focus" }, drawPage()) : drawPage();
            return h("div", { className: "mp-deals-holder" },
                game.ModalLayer ? h(game.ModalLayer, { key: "layer", modal: true }, body) : body,
                drawQuestion());
        }

        // Deals as a screen of the hub, without a tab. Continue and the tabs stay the game's. Its id never leaves the interface.
        function joinScreens(Nav, Data) {
            if (screen || ui.open || !Nav || typeof Nav.set !== "function" || !Nav.onChange || !Data || !Array.isArray(Data.screens) || !Data.screensLUT || !std.preact)
                return;
            var on = true;
            var showing = false;
            var before = null;
            var original = Nav.set;
            class DealsScreen extends std.preact.Component {
                componentDidMount() {
                    pages.push(this);
                }

                componentWillUnmount() {
                    var self = this;
                    pages = pages.filter(function (p) { return p !== self; });
                }

                render() {
                    if (!mounted)
                        return h("div", null);
                    var body;
                    try {
                        body = [drawPage(), drawQuestion()];
                    }
                    catch (e) {
                        if (std.log && std.log.error)
                            std.log.error("deals: page: " + ((e && e.message) || e));
                        later(0, hide);
                        return h("div", null);
                    }
                    return game.FDiv ? h(game.FDiv, { handleInput: onInput, rootClassName: "mp-deals-screen" }, body) : h("div", { className: "mp-deals-screen" }, body);
                }
            }
            var entry = { id: SCREEN, parent: 0, label: "Deals", descr: "", icon: "/img/icons/swap.svg", isMenu: false,
                hasUIBackground: true, uiBackgroundModifier: "teamManagement", component: DealsScreen };
            var heard = function (request) {
                var was = showing;
                showing = !!request && request.screenID === SCREEN;
                if (!showing)
                    before = request;
                if (was && !showing)
                    hide();
            };
            var mine = function (id, extraProps, parentOverride) {
                // The game still believes it is on the screen before this one, and would ignore a way back to it.
                if (on && showing && id === (Nav.get() || HOME)) {
                    Nav.onChange.dispatch({ screenID: id, extraProps: Array.isArray(extraProps) ? { context: extraProps } : extraProps || {}, parentOverride: parentOverride || 0 });
                    return undefined;
                }
                return original.apply(this, arguments);
            };
            Data.screens.push(entry);
            Data.screensLUT[SCREEN] = entry;
            Nav.onChange.add(heard);
            Nav.set = mine;
            screen = {
                go: function () { if (!showing) Nav.onChange.dispatch({ screenID: SCREEN, extraProps: {}, parentOverride: 0 }); },
                leave: function () { if (showing) Nav.onChange.dispatch(before || { screenID: Nav.get() || HOME, extraProps: {}, parentOverride: 0 }); },
                remove: function () {
                    screen.leave();
                    on = false;
                    if (Nav.set === mine)
                        Nav.set = original;
                    Nav.onChange.remove(heard);
                    var i = Data.screens.indexOf(entry);
                    if (i >= 0)
                        Data.screens.splice(i, 1);
                    delete Data.screensLUT[SCREEN];
                }
            };
            redraw();
        }

        // The way in from the room page.
        function door(el) {
            var root = null;
            var draw = function (gone) {
                var c = ctx();
                var open = deals().filter(isOpen);
                var asks = open.filter(function (d) { return mine(d, c.me); }).length;
                root = std.preact.render(gone ? "" : h(Kit.Button, { size: "l", label: asks ? "Deals: " + asks + " for you" : open.length ? "Deals: " + open.length + " open" : "Deals", focus: true, onSelect: function () { show(null); } }), el, root);
            };
            doors.push(draw);
            draw();
            return function () {
                doors = doors.filter(function (d) { return d !== draw; });
                draw(true);
            };
        }

        function toast(head) {
            return !!head && !!Kit.toast && Kit.toast(head.over, { text: head.title + ". " + (Hub ? "Open Deals on the room page." : "Open Deals to see it."), tone: head.tone || "live" });
        }

        // Each offer to answer and each result once, with the game's own toast. What the list shows at that moment is not told again.
        function announce(all, c) {
            var fresh = all.filter(function (d) { return mine(d, c.me) && !told[d.id + "-" + num(d.revision)]; });
            var ended = all.filter(function (d) { return news[d.id] && d.status !== "offered"; });
            var listed = ui.open && ui.id === null && !ui.make;
            if (fresh.length && (listed || toast(headline(fresh, c.me, {}, c))))
                fresh.forEach(function (d) { told[d.id + "-" + num(d.revision)] = true; });
            ended.forEach(function (d) {
                if (listed || toast(headline([d], c.me, news, c)))
                    delete news[d.id];
            });
        }

        if (std.wayOut)
            std.wayOut(function () { return ui.open && !(game.FDiv && game.inputs); }, back);
        peekGame("ModalLayer", "common/components/ModalLayer", "ModalLayer");
        peekGame("FDiv", "common/components/FDiv", "FDiv");
        peekGame("inputs", "common/core/InputTypes", "InputName");
        peekGame("CharacterImage", "project/components/CharacterImage", "CharacterImage");
        peekGame("Header", "project/modules/teamManagement/TeamManagementHeader", "TeamManagementHeader");
        peekGame("RowStepper", "project/components/RowStepper", "RowStepper");
        peekGame("StaffTile", "project/modules/staff/StaffTile", "StaffTileSkin");
        peekGame("TeamLogoBig", "project/components/TeamLogo", "TeamLogoBig");
        peekGame("Dialog", "project/modules/dialogsModule/components/HorizontalDialogBox");
        peekGame("format", "common/util/LocalisationUtil");
        peekGame("words", "common/core/Localisation");
        if (Kit.ready)
            Kit.ready().then(function () { redraw(); });

        var wanted = ["project/utils/TeamManagementNavigation", "project/data/TeamManagementData"];
        var there = std.game && typeof std.game.peek === "function" ? wanted.map(function (id) { return std.game.peek(id); }) : [];
        if (there[0] && there[1])
            joinScreens(there[0], there[1]);
        else if (std.game && typeof std.game.require === "function")
            Promise.all(wanted.map(function (id) { return std.game.require(id); })).then(function (m) { if (mounted) joinScreens(m[0], m[1]); }, function () { });
        var shut = Hub && typeof Hub.fill === "function" && std.preact ? Hub.fill("hub.continue", door) : null;

        var unwatch = store.watch(pick, update);
        var unhear = typeof store.on === "function" ? store.on("notice", onNotice) : null;
        var open = function (id) { if (mounted) show(id === undefined ? null : id); };
        opener = open;
        update();

        return function () {
            if (!mounted)
                return;
            unwatch();
            if (typeof unhear === "function")
                unhear();
            outbox = null;
            unsent = null;
            hide();
            if (shut)
                shut();
            if (screen)
                screen.remove();
            screen = null;
            mounted = false;
            if (opener === open)
                opener = null;
            timers.forEach(function (t) { t.remove(); });
            timers = [];
            if (line)
                line.remove();
            line = null;
            still();
            release();
        };
    }

    function questionText(a) {
        switch (a.answer) {
        case "accept": return { title: "Accept this deal?", good: true, text: "You can't take a yes back. The change comes when the day moves on." };
        case "counter": return { title: "Send your terms?", good: true, text: "The other manager then says yes or no to them." };
        case "withdraw": return { title: "Take the offer back?", good: false, text: "The other manager can't accept it any more." };
        default: return { title: "Decline this deal?", good: false, text: "The offer ends and nothing changes." };
        }
    }

    return {
        id: "deals",
        model: {
            KINDS: KINDS, REASONS: REASONS, TTL_MS: TTL_MS,
            book: book, ctxOf: ctxOf, subject: subject, lines: lines, nudge: nudge, sameTerms: sameTerms, timeLeft: timeLeft, gives: gives, listNote: listNote,
            phase: phase, reasonText: reasonText, view: view, pendingGone: pendingGone, headline: headline, changes: changes,
            seasonOf: seasonOf, startProblem: startProblem, partners: partners, offerKinds: offerKinds, driverProblem: driverProblem,
            designProblem: designProblem, firstTerms: firstTerms, draftOf: draftOf, offerBody: offerBody, confirmed: confirmed, refusal: refusal, refusedText: refusedText,
            standing: standing, questionText: questionText, plainMoney: plainMoney
        },
        // For the hub, the inbox and the room page: opens one deal, or the list without an id. False when no room is on.
        open: function (id) {
            if (!opener)
                return false;
            opener(id);
            return true;
        },
        mount: mount
    };
});
