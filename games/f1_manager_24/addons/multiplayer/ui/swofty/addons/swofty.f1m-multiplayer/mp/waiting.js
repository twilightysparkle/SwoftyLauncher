// The race weekend up to the start of each session: who is ready, who is not, what happens next, and a shared start.
// The game's own Continue button says it. What it has no room for stands in the game's own right column: under the session's
// details on the overview, as the last panel on the set-up screen. Nothing here moves while a player waits.
define(["./kit", "./motion", "./native", "./note", "./words", "./table"], function (Kit, Motion, Native, Note, Words, Table) {
    "use strict";

    var LONG_MS = 60000;
    var AGAIN_MS = 60000;
    var TOAST_MS = 6000;
    var SILENT_MS = 6000;
    var SAID_MS = 6000;
    var LIGHTS_MS = 1500;
    var LIGHTS_REDUCED_MS = 900;
    var PRESS_MS = 5000;
    var START_MS = 60000;
    var KEPT_MS = 500;
    var OUT_TRIES = 20;
    var NAME_CUTS = [16, 12, 8, 5, 3];
    var PARTS_MIN = 3;
    var ROWS = { overview: 4, setup: 3 };
    var NAVIGATION = "project/utils/RaceWeekendNavigation";
    var SCREENS = "project/data/RaceWeekendScreens";
    var CONTINUE = "project/components/ContinueButton";
    var LOCALISATION = "common/core/Localisation";
    var TOASTS = "project/utils/NotificationsService";
    var TOAST_BOX = "project/modules/teamManagement/NotificationsContainer";
    var SETUP_VIEW = "project/modules/raceWeekend/PreSessionView";
    var OVERVIEW_VIEW = "project/modules/raceWeekend/sessionOverview/SessionOverviewContent";
    var WEEKEND_VIEW = "RaceWeekend";
    // While one of these is on screen, the room link's line stays quiet.
    var EXPLAINS = ["behind", "goingin", "running"];
    var RACE_NEEDS = ["race.read", "race.control", "race.puppet"];
    var OVERVIEW = ["SessionOverview", "SessionOverviewPostPractice", "SessionOverviewDriverGoals", "SessionOverviewPreRace"];
    var SETUP = ["PreSession"];
    var CHOICE = ["SessionOptions"];
    // The last page of a session's results: its Continue leaves the session.
    var LAST = ["PostPracticeSummary", "PostQualifyingSummary"];
    var PARTS_BUTTON = /PRE_SESSION_CAR_X_COMPONENTS/;
    // Pages of the set-up where the game's Continue isn't there to say it.
    var INSIDE = ["CarSetup", "PreSessionDriverSetup", "PreSessionCarStrategy", "StrategyViewSelection", "StrategyViewEditor", "Warehouse",
        "WarehouseAerodynamicPart", "WarehousePowerTrainPart", "WarehouseManufacture", "WarehouseNewDesign", "SessionOverviewCircuitInfo"];
    var STAGES = {
        1: "Practice 1", 2: "Practice 2", 4: "Practice 3", 5: "Qualifying 1", 6: "Qualifying 2", 7: "Qualifying 3", 9: "the race",
        12: "the sprint", 14: "Sprint Qualifying 1", 15: "Sprint Qualifying 2", 16: "Sprint Qualifying 3"
    };
    var CODES = { P1: 1, P2: 2, P3: 4, Q1: 5, Q2: 6, Q3: 7, RACE: 9, SPRINT: 12, SQ1: 14, SQ2: 15, SQ3: 16 };
    var NEVER = /can't|are off in your game/;
    var TIGHT = [5, 6, 7, 14, 15, 16];
    // The parts of a qualifying that another one comes after.
    var PARTS = [5, 6, 14, 15];
    var ORDER = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10];

    function list(v) {
        return Array.isArray(v) ? v : [];
    }

    function has(all, one) {
        return list(all).indexOf(one) >= 0;
    }

    function cap(text) {
        var s = String(text || "");
        return s.charAt(0).toUpperCase() + s.slice(1);
    }

    function sentence(text) {
        var s = cap(String(text || "").trim());
        return !s || /[.!?]$/.test(s) ? s : s + ".";
    }

    function names(people) {
        return Kit.names(people.map(function (m) { return m.name || "A player"; }));
    }

    function stageOf(v) {
        if (typeof v === "number")
            return v;
        if (typeof v === "string")
            return CODES[v.trim().toUpperCase()] || Number(Object.keys(STAGES).filter(function (k) {
                return STAGES[k].replace("the ", "").toUpperCase() === v.trim().toUpperCase();
            })[0]) || null;
        if (v && typeof v === "object")
            return stageOf(v.session_type !== undefined ? v.session_type : v.stage);
        return null;
    }

    function stageName(stage) {
        return STAGES[stage] || "the session";
    }

    // Below 0: a comes before b in this weekend. null when either is not part of it.
    function compare(order, a, b) {
        var all = list(order).length ? order : ORDER;
        var i = all.indexOf(a);
        var j = all.indexOf(b);
        return i < 0 || j < 0 ? null : i - j;
    }

    // The sessions from `from` up to, but without, `to`.
    function between(order, from, to) {
        var all = list(order).length ? order : ORDER;
        var i = all.indexOf(from);
        var j = all.indexOf(to);
        return i < 0 || j <= i ? [] : all.slice(i, j).filter(function (s) { return !!STAGES[s]; });
    }

    // Whether this player's game is known to be unable to show live sessions. Unknown counts as able.
    function cannotRace(m) {
        var l = m && m.live;
        if (!l || typeof l !== "object")
            return false;
        if (list(l.missing).some(function (c) { return /^race\./.test(String(c)); }))
            return true;
        var caps = l.capabilities;
        if (!caps || typeof caps !== "object" || !Object.keys(caps).length)
            return false;
        return RACE_NEEDS.some(function (c) { return caps[c] !== "ok"; });
    }

    function screenKind(ctx) {
        if (ctx.view !== WEEKEND_VIEW || ctx.raceView)
            return null;
        return has(OVERVIEW, ctx.screen) ? "overview" : has(SETUP, ctx.screen) ? "setup" : has(CHOICE, ctx.screen) ? "choice" : null;
    }

    function read(state, ctx) {
        var live = (state && state.room && state.live) || null;
        if (!live)
            return null;
        var members = list(live.members);
        var me = members.filter(function (m) { return m.id === live.me; })[0];
        if (!me)
            return null;
        var host = members.filter(function (m) { return m.host; })[0] || null;
        var race = live.race || null;
        var gate = (race && race.gate) || null;
        var waited = gate ? members.filter(function (m) { return has(gate.waiting_for, m.id); }) : [];
        var others = members.filter(function (m) { return m.id !== me.id && m.connected && !m.spectator; });
        var hostStage = race ? stageOf(race.session) : null;
        var own = typeof ctx.stage === "number" && STAGES[ctx.stage] ? ctx.stage : null;
        var stage = own || (gate && stageOf(gate.session)) || null;
        var ahead = null;
        if (race && !gate && hostStage !== null && race.in_session !== false)
            ahead = stage === null ? 0 : compare(ctx.order, hostStage, stage);
        return {
            state: state, live: live, members: members, me: me, host: host, race: race, gate: gate, waited: waited, others: others,
            stage: stage, hostStage: hostStage, ahead: ahead, kept: !!ctx.kept, isHost: !!me.host, kind: screenKind(ctx), ctx: ctx,
            hostName: (host && host.name) || "The host"
        };
    }

    function partsOf(r, id) {
        return list(r.gate && r.gate.parts).filter(function (p) { return p.member === id; });
    }

    function iAmReady(r) {
        if (r.isHost)
            return !!r.gate || r.kept;
        return r.gate ? r.gate.ready === true && !has(r.gate.waiting_for, r.me.id) : r.kept && !(r.race && r.race.session_ready === false);
    }

    // Who the start stands still for: players who still change their set-up. An older room names none.
    function working(r) {
        return r.waited.filter(function (m) { return m.id !== r.me.id && has(r.gate.working, m.id); });
    }

    // Why the start waits, in one line.
    function waitLine(r, others) {
        if (r.gate.stopped)
            return (r.isHost ? "You" : r.hostName) + " stopped the countdown";
        var busy = working(r);
        return busy.length ? names(busy) + (busy.length > 1 ? " are" : " is") + " still on the set-up"
            : (others.length === 1 && Words.says(others[0], r.isHost)) || "Waiting for " + names(others);
    }

    function setupOf(r, id) {
        var s = r.race && r.race.setup;
        var one = s && typeof s === "object" ? s[id] : null;
        return one === "ready" || one === "working" ? one : null;
    }

    function stand(r, m) {
        var mine = m.id === r.me.id;
        if (m.spectator)
            return { tone: "idle", text: "Watching" };
        if (!mine && !m.connected)
            return { tone: "lost", text: "Away" };
        if (m.blocked)
            return { tone: "lost", text: "Can't play" };
        if (cannotRace(m))
            return { tone: "warning", text: "Can't play live" };
        if (r.gate) {
            if (partsOf(r, m.id).length)
                return { tone: "warning", text: "Needs parts" };
            if (r.gate.stopped && m.host)
                return { tone: "waiting", text: "Stopped it" };
            var waits = mine ? !iAmReady(r) : has(r.gate.waiting_for, m.id);
            return waits ? { tone: "waiting", text: "Setting up" } : { tone: "ready", text: "Ready" };
        }
        if (m.host && !r.isHost && r.ahead !== null && r.ahead >= 0)
            return { tone: "live", text: "In " + stageName(r.hostStage) };
        if (mine)
            return iAmReady(r) ? { tone: "ready", text: "Ready" } : { tone: "waiting", text: "Setting up" };
        var known = setupOf(r, m.id);
        if (known)
            return known === "ready" ? { tone: "ready", text: "Ready" } : { tone: "waiting", text: "Setting up" };
        return m.host ? { tone: "waiting", text: "Not started yet" } : { tone: "idle", text: "" };
    }

    function players(r) {
        var weight = { warning: 0, waiting: 1, lost: 2, live: 3, ready: 4, idle: 5 };
        return r.members.map(function (m, i) {
            var s = stand(r, m);
            return { id: m.id, name: m.name || "A player", team: m.team, me: m.id === r.me.id, host: !!m.host, away: !m.connected && m.id !== r.me.id,
                tone: s.tone, text: s.text, at: i };
        }).sort(function (a, b) { return weight[a.tone] - weight[b.tone] || a.at - b.at; });
    }

    function partOf(p) {
        return String(p.part || "part").replace(/_/g, " ") + " on car " + (p.player_car || p.car);
    }

    function partsLine(parts, whose) {
        var said = parts.slice(0, 2).map(partOf);
        var more = parts.length > 2 ? " and " + (parts.length - 2) + " more" : "";
        return whose + " set-up still needs: " + said.join(", ") + more + ".";
    }

    // For the toast, which has two short rows.
    function partsShort(parts) {
        return "Fit first: " + partOf(parts[0]) + (parts.length > 1 ? " and " + (parts.length - 1) + " more" : "") + ".";
    }

    // title is drawn only while the game's button doesn't say it. later: shown only once the wait is long.
    function say(kind, tone, title, text, extra) {
        return Object.assign({ kind: kind, tone: tone, title: title, text: text || "", help: "", actions: [], countdown: null, people: true, later: false }, extra || {});
    }

    // The room link says these alone, and what the band knows is no longer true then.
    function linkOnly(state, ctx) {
        return ctx.silent || !!(state.link && state.link.state === "closed") || !!(state.live && typeof (list(state.live.members).filter(function (m) { return m.id === state.live.me; })[0] || {}).blocked === "string");
    }

    function pauseReason(r) {
        return (r.live.paused.name || "A player") + "'s game can't do something this room needs.";
    }

    function atGate(r) {
        var g = r.gate;
        var others = r.waited.filter(function (m) { return m.id !== r.me.id; });
        var mine = partsOf(r, r.me.id);
        if (g.stopped && r.isHost)
            return say("stopped", "waiting", waitLine(r, others), "The session starts once you let it go on.", { actions: [{ id: "ready", label: "Let it go on" }] });
        if (!r.waited.length)
            return null;
        if (r.me.spectator)
            return say("watching", "waiting", "Waiting for " + (names(others) || r.hostName), "You're watching. You don't need to do anything.");
        if (!r.isHost && !iAmReady(r)) {
            if (r.kept && !mine.length)
                return say("unready", "waiting", "You're not ready", "Tell the room when your cars are set.", { actions: [{ id: "ready", label: "I'm ready" }] });
            return say("yourturn", "waiting", r.hostName + " waits for you", mine.length ? partsLine(mine, "Your") : "",
                { help: "You can also start with the set-up as it is." });
        }
        var asking = others.filter(function (m) { return partsOf(r, m.id).length; });
        var timed = others.filter(function (m) { return !partsOf(r, m.id).length; });
        var text = asking.slice(0, 1).map(function (m) { return partsLine(partsOf(r, m.id), (m.name || "A player") + "'s"); });
        if (r.isHost && mine.length)
            text.unshift(partsLine(mine, "Your"));
        if (!others.length)
            return say("ownparts", "warning", "Your car isn't ready", text.concat("Fit the parts. The session starts by itself after that.").join(" "));
        var may = others.filter(function (m) { return has(g.can_start_without, m.id); });
        var held = asking.filter(function (m) { return !has(g.can_start_without, m.id); });
        if (r.isHost && held.length)
            text.push("You can start without " + names(held) + " " + PARTS_MIN + " minutes after their game asked for parts.");
        return say("gate", "waiting", waitLine(r, others), text.join(" "), {
            countdown: !r.isHost || !timed.length || working(r).length ? null : asking.length ? names(timed) : "them",
            help: r.isHost ? "Ask " + names(others) + " what they need" + (may.length ? ", or start without them." : ".")
                : "Ask " + names(others) + " what they need. " + r.hostName + " can also start without them.",
            actions: r.isHost ? g.can_stop ? [{ id: "unready", label: "Stop the countdown" }] : [] : [{ id: "unready", label: "I'm not ready yet" }]
        });
    }

    // Whether the host's career comes to this guest by itself.
    function comes(r) {
        return !r.isHost && (!!(r.race && r.race.follow) || r.me.career === "loading" || r.me.career === "coming" || r.live.not_live_kind === "importing");
    }

    function hostRuns(r) {
        var name = stageName(r.hostStage);
        if (r.me.spectator)
            return say("watching", "live", cap(name) + " is running", "You're watching. You don't need to do anything.", { people: false });
        if (r.ahead > 0 && comes(r))
            return say("behind", "live", r.hostName + " is in " + name, r.hostName + "'s career is on its way to your game. You don't need to do anything.", { people: false });
        if (r.ahead > 0) {
            var missed = between(r.ctx.order, r.stage, r.hostStage);
            return say("behind", "live", r.hostName + " is in " + name,
                "Simulate " + (missed.length > 1 ? missed.map(stageName).join(", ") : stageName(r.stage)) + " to catch up. You join " + r.hostName + " in " + name + ".",
                { people: false, help: "The results that count come from " + r.hostName + "'s game, so simulating costs you nothing." });
        }
        if (r.kept)
            return say("goingin", "live", "Joining " + name, "", { people: false, later: true,
                help: "Still here? You can join the next session. Tell " + r.hostName + " you're stuck, so they start it together with you." });
        return say("running", "live", cap(name) + " is running", "", { people: false, silent: true });
    }

    function beforeStart(r) {
        if (r.isHost || r.me.spectator || !iAmReady(r))
            return null;
        return say("forhost", "waiting", "Waiting for " + r.hostName, "", { later: true,
            help: "This takes long. Ask " + r.hostName + " how far they are: only they can start the session." });
    }

    function pick(r) {
        if (r.live.host_left)
            return null;
        if (r.live.not_live && !(r.race && (r.gate || r.ahead > 0) && !NEVER.test(r.live.not_live)))
            return null;
        // A session start doesn't wait for the pause, so while one is open it is shown and the pause is only named.
        if (r.live.paused && (!r.gate || r.live.paused.member === r.me.id))
            return null;
        if (!r.gate && !r.others.length)
            return null;
        if (r.gate) {
            var start = atGate(r);
            if (start && r.live.paused) {
                start.text = (start.text + " " + pauseReason(r)).trim();
                start.explains = true;
            }
            return start;
        }
        if (r.members.some(function (m) { return !m.spectator && (m.connected || m.id === r.me.id) && cannotRace(m); }))
            return null;
        if (!r.isHost && r.ahead !== null && r.ahead >= 0)
            return hostRuns(r);
        return beforeStart(r);
    }

    // The one line under the game's "Manage session" and "Simulate session", or null. ctx.led: module options is in and has
    // that page for a guest. Without it the guest presses the button, and one who is behind has to simulate.
    function choice(state, ctx) {
        if (!state || !state.room || screenKind(ctx) !== "choice" || linkOnly(state, ctx))
            return null;
        var r = read(state, ctx);
        if (!r || !r.others.length || r.live.host_left || r.live.paused || r.live.not_live || r.members.some(cannotRace))
            return null;
        if (r.isHost) {
            var open = r.others.filter(function (m) { return !m.spectator && setupOf(r, m.id) === "working"; });
            return (open.length ? names(open) + (open.length > 1 ? " are" : " is") + " still setting up. " : "")
                + "Manage it and everyone races with you. Simulate it and it's skipped for everyone.";
        }
        if (ctx.led || r.me.spectator || r.ahead > 0)
            return null;
        return r.ahead === 0 ? cap(stageName(r.hostStage)) + " already runs. Press Manage session, not Simulate, to join it."
            : "Press Manage session, not Simulate, to race with " + r.hostName + ".";
    }

    // Whether an open session start waits for this player. null: the room doesn't say right now.
    function myTurn(state, ctx) {
        if (state && state.room && !state.live)
            return null;
        var r = read(state, ctx);
        return !!r && !!r.gate && !r.isHost && !r.me.spectator && !iAmReady(r);
    }

    // What the toast says to a player the room waits for on a page without Continue, or null.
    function reminder(state, ctx) {
        if (ctx.view !== WEEKEND_VIEW || ctx.raceView || !has(INSIDE, ctx.screen) || !state || !state.room || linkOnly(state, ctx) || !myTurn(state, ctx))
            return null;
        var r = read(state, ctx);
        var v = pick(r);
        if (!v)
            return null;
        var mine = partsOf(r, r.me.id);
        return { title: "The room is waiting for you", text: mine.length ? partsShort(mine) : v.kind === "unready" ? "Go back and press I'm ready." : "Finish here, go back and press the start button." };
    }

    // What stands in the game's right column, or null. ctx: view, screen (the game's weekend screen), stage, order, kept (this
    // game's start press is held), silent (the launcher has not answered for a while), long (this wait takes long).
    function view(state, ctx) {
        var kind = screenKind(ctx);
        if (!state || !state.room || !kind || kind === "choice" || linkOnly(state, ctx))
            return null;
        var r = read(state, ctx);
        var v = r && pick(r);
        if (!v)
            return null;
        v.key = v.kind + ":" + (r.stage !== null ? r.stage : "");
        v.place = kind;
        v.said = !!button(state, ctx);
        var all = v.people ? players(r) : [];
        var room = kind === "overview" && has(TIGHT, r.stage) ? 2 : ROWS[kind];
        var rest = all.slice(all.length > room ? room - 1 : room);
        v.players = all.slice(0, all.length - rest.length);
        v.rest = rest.length ? { count: rest.length, ready: rest.filter(function (p) { return p.tone === "ready"; }).length } : null;
        return v;
    }

    // The room starts by itself without those whose set-up asks for nothing. Only the host's launcher knows when.
    function startsIn(r, others, left) {
        return r.isHost && left && !working(r).length && !others.some(function (m) { return partsOf(r, m.id).length; }) ? ", starts in " + left + " s" : "";
    }

    // How many of the players are ready, for every player the same, or null when the room doesn't say.
    function count(r) {
        var players = r.members.filter(function (m) { return !m.spectator && (m.connected || m.id === r.me.id); });
        if (players.length < 2 || !(r.gate || (r.race && r.race.setup)))
            return null;
        var ready = players.filter(function (m) {
            if (m.id === r.me.id)
                return iAmReady(r);
            return r.gate ? !has(r.gate.waiting_for, m.id) : setupOf(r, m.id) === "ready";
        });
        return ready.length + " of " + players.length;
    }

    // What the player who isn't ready gets to press, and what the one who is has said.
    function counted(r, word) {
        var n = count(r);
        return n ? word + ", " + n : word;
    }

    function nextStage(ctx) {
        var all = list(ctx.order).length ? ctx.order : ORDER;
        var i = all.indexOf(ctx.stage);
        return i < 0 ? null : all.slice(i + 1).filter(function (s) { return !!STAGES[s]; })[0] || null;
    }

    // The guest's button while the host's career is on its way: it takes no press. Without a word of the room on where the
    // career is, module loadlock decides how long the page is locked.
    function coming(r) {
        var follow = r.race && r.race.follow;
        if (!follow && !r.me.career)
            return { subLabel: Words.loading(r.host) };
        var loads = r.me.career === "loading" || r.live.not_live_kind === "importing" || (follow && follow.step === "loading");
        var next = follow && stageOf(follow.to);
        return { label: loads ? Words.loading(r.host) : Words.forHost(r.host), disabled: true,
            subLabel: next ? "Next is " + stageName(next) : loads ? "Your cars wait until it is in" : Words.says(r.host) || "The career comes by itself" };
    }

    // What this page saw of the start this player pressed: { stage, kept, lost, since }. `since`: the room let it go, and the
    // race isn't there yet. The game forgets the press as the start goes through, and the room's word on it goes soon after.
    function startSeen(was, state, ctx, now) {
        var r = read(state, ctx);
        if (!r || r.me.spectator || r.live.host_left || !r.others.length || r.ahead > 0)
            return null;
        var t = was && (r.stage === null || was.stage === r.stage) ? was : { stage: r.stage, kept: false, lost: null, since: null };
        var lost = r.kept ? null : t.kept ? now : t.lost;
        var pressed = r.kept || (lost !== null && now - lost < PRESS_MS);
        var open = !!r.gate && (r.gate.stopped || r.waited.length > 0);
        return { stage: t.stage, kept: r.kept, lost: lost, since: open ? null : t.since !== null ? t.since : r.gate && pressed ? now : null };
    }

    // A start that never comes gives the button back after a minute.
    function starting(seen, now) {
        return !!seen && seen.since !== null && now - seen.since < START_MS;
    }

    // The room with every player's name cut to `most` letters.
    function withShortNames(state, most) {
        var members = list(state.live.members).map(function (m) {
            var letters = Array.from(String(m.name || ""));
            return letters.length > most ? Object.assign({}, m, { name: letters.slice(0, most - 1).join("").trim() + "\u2026" }) : m;
        });
        return Object.assign({}, state, { live: Object.assign({}, state.live, { members: members }) });
    }

    // The button's words, with the names cut only where the second row has no room for them: what the player does counts more.
    function button(state, ctx) {
        return NAME_CUTS.reduce(function (said, most) {
            return said && said.subLabel && Words.width(said.subLabel) > Words.ROW ? wordsOf(withShortNames(state, most), ctx) : said;
        }, wordsOf(state, ctx));
    }

    // Which teams of a qualifying session's table still have a car in, once its first or second part is over: { left, field }.
    // Null on any other page, and while the table isn't there.
    function knockout(std, screen, stage) {
        var type = screen === "PostQualifyingSummary" ? Table.typeAt(screen, stage) : null;
        var part = type === null ? 3 : Table.TABLES[type].part;
        if (part > 2 || !std.race)
            return null;
        var rows = Table.read(std, type);
        var teams = rows.map(function (r) { return (std.race.driver(r.id) || {}).teamId; });
        if (teams.some(function (t) { return typeof t !== "number"; }) || !rows.some(function (r) { return r.gone === part; }))
            return null;
        return { left: teams.filter(function (t, i) { return !rows[i].gone; }), field: teams };
    }

    // The game simulates the rest of qualifying once both cars of its own player are out, whoever else is still in. Whose
    // game does: "all" when it is the host's, "own" when it is only this player's and another one is in. Null when it goes on.
    function simulates(r, out) {
        if (!out || r.live.not_live || r.live.host_left || !r.host || !r.others.length)
            return null;
        var racing = r.members.filter(function (m) { return !m.spectator && (m.connected || m.id === r.me.id) && !cannotRace(m) && has(out.field, m.team); });
        var gone = function (m) { return has(racing, m) && !has(out.left, m.team); };
        if (gone(r.host))
            return "all";
        return gone(r.me) && racing.some(function (m) { return has(out.left, m.team); }) ? "own" : null;
    }

    // That line, as a text of the add-on's in the game's language. Null where this game has no words for it.
    function simulated(r, ctx) {
        var whose = has(PARTS, ctx.stage) ? simulates(r, ctx.out) : null;
        var key = whose && "[F1M_SIMULATES_" + whose.toUpperCase() + "_" + ctx.stage + "]";
        return key && (!ctx.reads || ctx.reads(key)) ? key : null;
    }

    // The words of the game's own start button, or null to leave them alone. `ready`: what a press tells the room, for a
    // player whose start the room already has. `disabled`: a press does nothing now, and the button looks like it.
    function wordsOf(state, ctx) {
        var r = read(state, ctx);
        if (!r || r.me.spectator || ctx.silent || linkOnly(state, ctx))
            return null;
        var leaves = leaving && leaving.screen === ctx.screen ? leaving : null;
        if (ctx.view === WEEKEND_VIEW && !ctx.raceView && (leaves || has(LAST, ctx.screen))) {
            var next = r.others.length ? nextStage(ctx) : null;
            var shared = leaves && Words.leaving(r, leaves, next && stageName(next));
            var line = !(leaves && leaves.kept) && simulated(r, ctx);
            if (line)
                return Object.assign({}, shared, { subLabel: line });
            if (shared)
                return shared;
            return next ? { subLabel: "Next is " + stageName(next) } : null;
        }
        if (r.kind !== "setup" && r.kind !== "overview")
            return null;
        if (r.live.host_left)
            return state.alone || r.kind === "overview" ? null : { label: r.kept ? "Ready" : "I'm ready", subLabel: r.hostName + " is away", disabled: r.kept || undefined };
        if (comes(r) && !r.gate)
            return coming(r);
        if ((ctx.starting || (r.race && r.race.scene)) && r.kind === "setup")
            return { label: Words.fit(Words.TITLE_ROW, ["Starting " + stageName(r.stage), "Starting the session"]), subLabel: "Everyone is ready", disabled: true };
        if (r.live.not_live && !r.gate)
            return offLive(r);
        if (!r.gate && !r.others.length)
            return null;
        var others = r.waited.filter(function (m) { return m.id !== r.me.id; });
        if (r.gate && r.gate.stopped && r.isHost)
            return r.kind === "overview" ? { subLabel: waitLine(r, others) } : { label: "Go on", subLabel: waitLine(r, others), ready: true };
        if (r.gate && !r.waited.length)
            return null;
        if (r.kind === "overview")
            return r.gate ? { subLabel: iAmReady(r) ? waitLine(r, others) : r.hostName + " waits for you" }
                : !r.isHost && r.ahead === 0 ? { subLabel: cap(stageName(r.hostStage)) + " is running, join it now" } : null;
        return r.gate ? atStart(r, others, ctx) : r.isHost ? hostSetup(r) : guestSetup(r);
    }

    // The room isn't live in this game: the press is the game's own, and only a press the core already has does nothing more.
    function offLive(r) {
        if (r.kind !== "setup")
            return null;
        var why = r.ahead > 0 ? r.hostName + " is in " + stageName(r.hostStage) : "Not live yet";
        return r.kept ? { label: r.isHost ? "Ready" : Words.forHost(r.host), subLabel: why, disabled: true } : { subLabel: why };
    }

    // A start the player pressed that doesn't count: a text of the add-on's in the game's language, where the start button is.
    var AGAIN = "[F1M_PRESS_AGAIN]";
    function lostStart(r) {
        return !r.kept && !!r.race && r.race.start_lost === true && (!r.ctx.reads || r.ctx.reads(AGAIN)) ? AGAIN : null;
    }

    // On the set-up while a session start is open.
    function atStart(r, others, ctx) {
        if (iAmReady(r))
            return others.length ? { label: counted(r, "Ready"), subLabel: waitLine(r, others) + startsIn(r, others, ctx.left), ready: r.isHost ? undefined : false,
                disabled: r.isHost || undefined } : null;
        var again = r.kept && !partsOf(r, r.me.id).length && !r.isHost;
        return { label: counted(r, "I'm ready"), subLabel: lostStart(r) || r.hostName + " waits for you", ready: again ? true : undefined };
    }

    function unable(r) {
        var who = r.members.filter(function (m) { return !m.spectator && (m.connected || m.id === r.me.id) && cannotRace(m); });
        if (!who.length)
            return null;
        return has(who, r.me) ? "Your game can't play live" : names(who) + " can't play live";
    }

    function hostSetup(r) {
        var open = r.others.filter(function (m) { return setupOf(r, m.id) !== "ready"; });
        var says = unable(r) || (!open.length ? "Everyone else is ready" : (open.length === 1 && Words.says(open[0], true)) || "Then waits for " + names(open));
        return r.kept ? { label: counted(r, "Ready"), subLabel: unable(r) || "Opening " + stageName(r.stage) } : { label: counted(r, "I'm ready"), subLabel: says };
    }

    function sessions(stage, to) {
        return to ? "up to " + stageName(to) : stageName(stage);
    }

    // The room's vote on simulating this session, or null: { yes, of, mine, host, decided, what, missing }.
    function vote(r) {
        var c = r.race && r.race.choice;
        if (!c || !c.by || (r.stage !== null && stageOf(c.stage) !== r.stage))
            return null;
        var asked = r.members.filter(function (m) { return has(c.asked, m.id); });
        var yes = asked.filter(function (m) { return c.by[m.id] === "simulate"; });
        return { yes: yes.length, of: asked.length, mine: c.by[r.me.id] === "simulate", host: !!r.host && c.by[r.host.id] === "simulate", counts: has(asked, r.me),
            decided: c.decided === "simulate", go: c.go === true, id: c.id, to: stageOf(c.to), what: sessions(stageOf(c.stage), stageOf(c.to)),
            missing: asked.filter(function (m) { return !has(yes, m); }) };
    }

    // The guest's button once the host wants to simulate. `vote`: what a press says.
    function guestVote(r) {
        var v = vote(r);
        if (!v || !v.host)
            return null;
        if (v.decided || !v.counts)
            return { label: "Simulating", subLabel: Words.fit(Words.ROW, [r.hostName + " simulates " + v.what, "The host simulates " + v.what]), disabled: true };
        var n = v.yes + " of " + v.of;
        return v.mine ? { label: "Simulate, " + n, subLabel: v.missing.length ? Words.waiting(v.missing, false) : "Everyone agrees", vote: null }
            : { label: "Simulate too, " + n, subLabel: Words.fit(Words.ROW, [r.hostName + " wants to simulate " + v.what, "The host wants to simulate " + v.what]), vote: "simulate" };
    }

    function guestSetup(r) {
        var race = r.race || {};
        var voting = r.ahead === null || r.ahead < 0 ? guestVote(r) : null;
        if (voting)
            return voting;
        var doing = Words.says(r.host);
        if (r.ahead > 0) {
            var where = r.hostName + " is in " + stageName(r.hostStage);
            return r.kept ? { label: Words.forHost(r.host), subLabel: where, disabled: true } : { subLabel: where };
        }
        if (r.ahead === 0)
            return r.kept ? { label: "Ready", subLabel: "Joining " + stageName(r.hostStage), disabled: true } : joinsIn ? { label: "Joining in " + joinsIn, subLabel: cap(stageName(r.hostStage)) + " already runs" }
                : { subLabel: "Join it now, it already runs" };
        var cant = unable(r);
        if (r.kept && race.session_ready === false)
            return { label: counted(r, "I'm ready"), subLabel: cant || doing || "Tell " + r.hostName + " when your cars are set", ready: true };
        if (r.kept)
            return { label: counted(r, "Ready"), subLabel: cant || doing || Words.fit(Words.ROW, ["Waiting for " + r.hostName + " to start", "Waiting for " + r.hostName]), ready: race.session_ready === true ? false : undefined,
                disabled: race.session_ready === true ? undefined : true };
        // The room says when a press counts. One that doesn't know has no such field.
        if (race.follow !== undefined && race.session_ready === null)
            return { label: Words.forHost(r.host), subLabel: cant || (r.host && r.host.step === "options" ? "Choosing: manage or simulate" : doing) || "Not ready for you yet", disabled: true };
        return { label: counted(r, "I'm ready"), subLabel: cant || lostStart(r) || doing || "Then waits for " + r.hostName };
    }

    // What the start lights compare from one change to the next.
    function startMark(state) {
        var race = (state && state.room && state.live && state.live.race) || null;
        var gate = (race && race.gate) || null;
        return { gate: !!gate, clear: !!gate && !gate.stopped && !list(gate.waiting_for).length, stage: gate ? stageOf(gate.session) : null,
            session: race ? stageOf(race.session) : null, running: !!race && race.in_session !== false };
    }

    // The stage whose lights go on now, or null: the last player got ready, or the held session began.
    function lightsFor(before, now) {
        if (!before || !before.gate || before.clear)
            return null;
        if (now.gate)
            return now.clear ? now.stage || before.stage || 0 : null;
        return now.running && before.stage !== null && now.session === before.stage ? before.stage : null;
    }

    // After a while without the host the core lets a guest's game go on by itself.
    function alone(state) {
        var said = list(state.notices).filter(function (n) { return n && n.kind === "host"; })[0];
        return !!said && /continue works/i.test(String(said.text || ""));
    }

    function pickState(state) {
        if (!state || !state.room)
            return null;
        var l = state.live;
        var race = l && l.race;
        var gate = race && race.gate;
        return {
            room: true, alone: alone(state), link: state.link || null, silent: /isn't answering/.test(String(state.error || "")),
            live: l ? {
                me: l.me, not_live: l.not_live || null, not_live_kind: l.not_live_kind || null, host_left: !!l.host_left, paused: l.paused || null,
                members: list(l.members).map(function (m) {
                    return { id: m.id, name: m.name, team: m.team, host: !!m.host, connected: m.connected !== false, spectator: !!m.spectator,
                        where: m.where || null, step: m.step || null, career: m.career || null, blocked: m.blocked || null, live: m.live ? { missing: m.live.missing, capabilities: m.live.capabilities } : null };
                }),
                race: race ? {
                    session: stageOf(race.session), in_session: race.in_session, setup: race.setup || null, session_ready: race.session_ready, follow: race.follow, choice: race.choice,
                    chooses: race.chooses, scene: race.scene || null, together: race.together || null,
                    gate: gate ? { session: stageOf(gate.session), waiting_for: gate.waiting_for, parts: gate.parts, ready: gate.ready, can_start_without: gate.can_start_without,
                        working: gate.working, stopped: gate.stopped === true, can_stop: gate.can_stop === true } : null
                } : null
            } : null
        };
    }

    var listeners = [];
    var bandFlag = {
        up: false,
        watch: function (fn) {
            listeners.push(fn);
            return function () { listeners = listeners.filter(function (f) { return f !== fn; }); };
        }
    };

    // The room's own queue of toasts, while mp/tell.js is in: say(args, still) is false when it can't take one.
    var sayFirst = null;

    function tellWith(say) {
        sayFirst = say || null;
    }

    var says = { here: false, options: false };
    // The seconds until module options presses the start for a guest whose host's session already runs, or null.
    var joinsIn = null;
    // The results page module together shares with the room, { stage, screen, kept }, or null.
    var leaving = null;
    var redrawWords = null;

    function explains(on, who) {
        says[who || "here"] = on;
        on = says.here || says.options;
        if (bandFlag.up === on)
            return;
        bandFlag.up = on;
        listeners.slice().forEach(function (fn) {
            try {
                fn(on);
            }
            catch (e) { return; }
        });
    }

    function buildColumn(std, api) {
        var h = Kit.h;

        // Drawn once a second on its own. Written into the element from outside, the text would go at every redraw of the panel.
        class Clock extends std.preact.Component {
            componentDidMount() {
                api.clock(this);
            }

            componentWillUnmount() {
                api.clock(null, this);
            }

            render() {
                return h("div", { className: "f1m-wait-clock" }, api.left());
            }
        }

        // Sits inside the game's own column and hears of changes itself, so the game's screen isn't drawn again for them.
        return class WaitingColumn extends std.preact.Component {
            constructor(props) {
                super(props);
                this.state = { n: 0, tight: null };
            }

            componentDidMount() {
                api.join(this);
                this.fit();
            }

            componentDidUpdate() {
                this.fit();
            }

            componentWillUnmount() {
                api.leave(this);
            }

            // The column is as tall as what the game shows above. Without room for the players, the button stays.
            fit() {
                var now = api.now();
                if (!now || !this.base || !this.base.getBoundingClientRect || this.state.tight === now.view.key)
                    return;
                if (this.base.getBoundingClientRect().bottom > window.innerHeight * 0.965)
                    this.setState({ tight: now.view.key });
            }

            render(props, state) {
                var now = api.now();
                return now && now.view.place === props.place ? this.draw(now, !!state && state.tight === now.view.key) : null;
            }

            draw(now, tight) {
                var v = now.view;
                var title = v.said ? (v.players.length ? "Players" : "Session start") : v.title;
                var help = now.long ? v.help : "";
                var text = now.error || help || v.text;
                var body = [];
                if (v.place === "overview" && text)
                    body.push(h(Kit.Text, { key: "text", className: "f1m-wait-text", tone: now.error ? "lost" : undefined }, text));
                if (!tight)
                    v.players.forEach(function (p) {
                        body.push(h(Kit.Value, { key: p.id, team: p.team, label: [p.name, Kit.nameTail(p)].filter(Boolean).join(" "), value: p.text || "-", tone: p.tone === "idle" ? undefined : p.tone }));
                    });
                if (!tight && v.rest)
                    body.push(h(Kit.Value, { key: "rest", label: v.rest.count + " more", value: v.rest.ready + " ready", tone: v.rest.ready === v.rest.count ? "ready" : undefined }));
                if (v.countdown)
                    body.push(h(Clock, { key: "clock" }));
                v.actions.forEach(function (a) {
                    body.push(h("div", { key: a.id, className: "f1m-wait-do" },
                        h(Kit.Button, { label: a.label, wide: true, focus: true, disabled: now.busy, onSelect: function () { api.press(a); } })));
                });
                return v.place === "overview"
                    ? h("div", { className: "f1m-wait" }, h(Kit.SubTitle, { text: title }), body)
                    : h("div", { className: "f1m-wait f1m-wait-panel" }, h(Kit.InfoPanel, { title: title, text: text || undefined, width: "100%" }, body));
            }
        };
    }

    function buildLine(std) {
        return class ChoiceLine extends std.preact.Component {
            render(props) {
                return Kit.h("div", { className: "f1m-wait-line" }, Kit.h(Kit.Text, null, props.text));
            }
        };
    }

    function buildLights(std) {
        var h = Kit.h;

        return class StartLights extends std.preact.Component {
            componentDidMount() {
                Motion.enter(this.base, "fade", { sound: false });
                if (Motion.sound)
                    Motion.sound("all-ready");
            }

            componentWillUnmount() {
                Motion.stop(this.base);
            }

            render(props) {
                return h("div", { className: Kit.cls("f1m-lights", props.still && "f1m-lights-still") },
                    h(Kit.Panel, { title: cap(stageName(props.stage)) }, h("div", { className: "f1m-lights-row" }, [1, 2, 3, 4, 5].map(function (n) {
                        return h("div", { key: n, className: "f1m-lights-one" }, h("div", { className: "f1m-lights-lit f1m-lights-" + n }));
                    }))));
            }
        };
    }

    function mount(std, store, act) {
        var gone = false;
        var handles = [];
        var shown = "";
        var feed = null;
        var columns = [];
        var line = null;
        var lineText = null;
        var lights = null;
        var lightsTimer = null;
        var waitKey = null;
        var longTimer = null;
        var long = false;
        var silentTimer = null;
        var silent = false;
        var clock = null;
        var clockTimer = null;
        var countdown = null;
        var busy = false;
        var error = null;
        var said = null;
        var saidTimer = null;
        var secondTimer = null;
        var native = Native.create(std);
        var patch = null;
        var places = {};
        var words = null;
        var picked = null;
        var seen = null;
        var startTimer = null;
        var keptTimer = null;
        var mark = null;
        var nav = null;
        var navScreen = null;
        var toasts = null;
        var toastBox = null;
        var toast = null;
        var turn = null;
        var weekend = std.screen.view === WEEKEND_VIEW;
        if (!weekend)
            return function () { };
        var releaseKit = typeof Kit.use === "function" ? Kit.use(std) : null;
        var data = weekend && std.game && std.game.data ? std.game.data : null;
        var stage = data ? data.get(["Weekend"], "currentStage", null) : null;
        var order = data ? data.get(["Weekend"], "weekendStageOrder", null) : null;
        var Column = buildColumn(std, {
            clock: setClock, left: left, press: press, now: function () { return feed; },
            join: function (c) { columns.push(c); },
            leave: function (c) { columns = columns.filter(function (x) { return x !== c; }); }
        });
        var Line = buildLine(std);
        var Lights = buildLights(std);
        var outs = {};
        var outTimer = null;

        // Read once for each page. A table that isn't there yet is looked for again.
        function outOf(screen) {
            var at = screen + " " + stage;
            if (outs.at !== at)
                outs = { at: at, tries: 0, out: null };
            if (!outs.out && !outTimer && data && screen === "PostQualifyingSummary" && outs.tries < OUT_TRIES) {
                outs.tries += 1;
                outs.out = knockout(std, screen, stage);
                if (!outs.out)
                    outTimer = setTimeout(function () { outTimer = null; redrawButton(); }, Table.READ_MS);
            }
            return outs.out;
        }

        function reads(key) {
            var words = std.game.peek && std.game.peek(LOCALISATION);
            var text = words && typeof words.translate === "function" ? words.translate(key) : null;
            return typeof text === "string" && !!text && text.indexOf(key.slice(1, -1)) < 0;
        }

        function context() {
            var screen = navScreen || std.screen.weekend;
            return { view: std.screen.view, screen: screen, out: outOf(screen), reads: reads, raceView: std.screen.current === "weekend", stage: stage, order: order, kept: !!(std.gate && std.gate.kept), silent: silent,
                starting: starting(seen, Date.now()), led: !!(std.shows && std.shows("options")),
                left: typeof store.gateLeft === "function" ? store.gateLeft() : gateLeft(store.get()) };
        }

        function left() {
            var s = countdown ? (typeof store.gateLeft === "function" ? store.gateLeft() : gateLeft(store.get())) : 0;
            return s ? "Starts without " + countdown + " in " + s + " s" : "";
        }

        function tick() {
            clearTimeout(clockTimer);
            clockTimer = null;
            if (gone || !clock)
                return;
            clock.setState({ n: ((clock.state && clock.state.n) || 0) + 1 });
            if (left())
                clockTimer = setTimeout(tick, 1000);
        }

        function setClock(c, was) {
            if (!c && clock !== was)
                return;
            clock = c;
            tick();
        }

        function redrawButton() {
            clearTimeout(secondTimer);
            var next = weekend ? button(picked, context()) : null;
            if (next && / in \d+ s$/.test(next.subLabel))
                secondTimer = setTimeout(redrawButton, 1000);
            if (next && said && !next.disabled)
                next = Object.assign({}, next, { subLabel: said });
            var text = JSON.stringify(next);
            if (text === JSON.stringify(words))
                return;
            words = next;
            if (patch)
                patch.redraw();
        }

        // Parts are missing: that button of the game leads to them and keeps its press and its second row.
        function toParts(props) {
            return PARTS_BUTTON.test(String((props && props.subLabel) || ""));
        }

        var presses = Native.presses(function (button) {
            if (!words || toParts(button.props))
                return null;
            if (words.disabled)
                return function () { };
            if (words.vote !== undefined)
                return function () { if (!busy) send(act.choice({ choice: words.vote, to: picked.live.race.choice.to, alone: false })); };
            return typeof words.ready === "boolean" ? function () { setReady(words.ready); } : null;
        });

        // A press on the game's button while the room has this player's start: it takes the ready back or gives it again.
        function setReady(ready) {
            if (!busy)
                send(act.ready({ ready: ready }));
        }

        function send(asked) {
            busy = true;
            said = null;
            clearTimeout(saidTimer);
            var done = function (r) {
                busy = false;
                if (gone || (r && r.ok !== false))
                    return;
                said = String((r && r.reason) || "The room didn't take it. Press again.");
                saidTimer = setTimeout(function () { said = null; redrawButton(); }, SAID_MS);
                redrawButton();
            };
            Promise.resolve(asked).then(done, function () { done(null); });
        }

        // The game shows one toast after another and has no way to take one back: ours is skipped the moment it is on screen
        // and no longer true. Anyone else's is left alone.
        function clearToast() {
            if (!toast || toast.wanted || !toastBox)
                return;
            var all = (toastBox.state && toastBox.state.notifications) || [];
            if (!all.length || all[all.length - 1].description !== toast.description)
                return;
            toast = null;
            try {
                toastBox.showNextNotification();
            }
            catch (e) {
                std.log.warn("waiting: the game's toast stays until its time is over", e);
            }
        }

        function dropToast() {
            if (toast)
                toast.wanted = false;
            clearToast();
        }

        function nudge() {
            if (gone || !turn)
                return;
            if (!toasts) {
                turn.late = true;
                return;
            }
            var says = reminder(picked, context());
            if (!says)
                return;
            dropToast();
            var mine = toast = { wanted: true, description: Note.description(std, Note.clip(says.title, says.text)) };
            var args = [says.title, 0, "img/icons/timer.svg", undefined, mine.description, { duration: TOAST_MS }];
            try {
                if (!sayFirst || !sayFirst(args, function () { return mine.wanted; }))
                    toasts.show.apply(toasts, args);
            }
            catch (e) {
                toast = null;
                std.log.warn("waiting: the game's toast failed", e);
            }
        }

        // One toast when the room starts to wait for this player, one more after a minute, then none until the next start.
        function watchTurn(at) {
            var mine = myTurn(picked, at);
            if (mine === false && turn) {
                clearTimeout(turn.timer);
                turn = null;
            }
            else if (mine && !turn) {
                turn = { late: false, timer: setTimeout(nudge, AGAIN_MS) };
                nudge();
            }
            if (toast && !(turn && reminder(picked, at)))
                dropToast();
        }

        function showLine(text) {
            if (text === lineText)
                return;
            lineText = text;
            if (line && text)
                line.update({ text: text });
            else if (text)
                line = std.ui.mount("raceweekend", Line, { text: text }, { live: false });
            else {
                line.remove();
                line = null;
            }
        }

        // The gate tells nobody when the kept start goes, and a button that says "Ready" would stay locked on it. It gets a
        // second look before that counts: a start that goes through is in the room's next word.
        function watchKept(missed) {
            clearTimeout(keptTimer);
            keptTimer = null;
            if (missed || (std.gate && std.gate.kept))
                keptTimer = setTimeout(function () {
                    keptTimer = null;
                    var kept = !!(std.gate && std.gate.kept);
                    if (!kept && missed)
                        draw();
                    else
                        watchKept(!kept);
                }, KEPT_MS);
        }

        function draw() {
            if (gone)
                return;
            watchKept(false);
            seen = startSeen(seen, picked, context(), Date.now());
            var at = context();
            if (!at.starting) {
                clearTimeout(startTimer);
                startTimer = null;
            }
            else if (startTimer === null)
                startTimer = setTimeout(function () { startTimer = null; draw(); }, START_MS - (Date.now() - seen.since));
            watchTurn(at);
            var v = lights ? null : view(picked, at);
            var key = v ? v.key : null;
            if (key !== waitKey) {
                waitKey = key;
                long = false;
                error = null;
                clearTimeout(longTimer);
                longTimer = v && v.help ? setTimeout(function () { long = true; draw(); }, LONG_MS) : null;
            }
            redrawButton();
            showLine(lights ? null : choice(picked, at));
            // Said by the button or here: either way the room link has nothing to add.
            explains(!!v && !std.inside && (has(EXPLAINS, v.kind) || !!v.explains));
            if (v && (v.silent || (v.later && !long)))
                v = null;
            var text = v ? JSON.stringify([v, long, busy, error]) : "";
            if (text === shown)
                return;
            shown = text;
            var before = feed && feed.view.place;
            var after = v && v.place;
            feed = v ? { view: v, long: long, busy: busy, error: error } : null;
            countdown = v ? v.countdown : null;
            if (before !== after)
                [before, after].forEach(function (p) { if (p && places[p]) places[p].redraw(); });
            columns.slice().forEach(function (c) { c.setState({ n: c.state.n + 1 }); });
            tick();
        }

        function press(a) {
            if (busy)
                return;
            busy = true;
            error = null;
            draw();
            Promise.resolve(act.ready({ ready: a.id === "ready" })).then(function (r) {
                busy = false;
                error = r && r.ok === false ? sentence(r.reason || "The room didn't take it") : null;
                draw();
            }, function () {
                busy = false;
                error = "The room didn't take it. Try again.";
                draw();
            });
        }

        function lightsOut() {
            clearTimeout(lightsTimer);
            lightsTimer = null;
            if (typeof window !== "undefined" && window.removeEventListener) {
                window.removeEventListener("keydown", lightsOut, true);
                window.removeEventListener("mousedown", lightsOut, true);
            }
            if (!lights)
                return;
            lights.remove();
            lights = null;
            draw();
        }

        function lightsOn(of) {
            lightsOut();
            var still = Motion.reduced();
            lights = std.ui.mount("raceweekend", Lights, { stage: of, still: still }, { live: false });
            lightsTimer = setTimeout(lightsOut, still ? LIGHTS_REDUCED_MS : LIGHTS_MS);
            if (typeof window !== "undefined" && window.addEventListener) {
                window.addEventListener("keydown", lightsOut, true);
                window.addEventListener("mousedown", lightsOut, true);
            }
        }

        function take(next) {
            if (gone)
                return;
            picked = next;
            var isSilent = !!(next && next.silent);
            if (!isSilent) {
                clearTimeout(silentTimer);
                silentTimer = null;
                silent = false;
            }
            else if (!silent && silentTimer === null)
                silentTimer = setTimeout(function () { silentTimer = null; silent = true; draw(); }, SILENT_MS);
            if (weekend) {
                var now = startMark(next);
                var of = lightsFor(mark, now);
                mark = now;
                if (of !== null)
                    lightsOn(of);
                else if (now.gate && !now.clear)
                    lightsOut();
            }
            draw();
        }

        function onNavigate(request) {
            navScreen = (request && nav.names[request.screenID]) || null;
            draw();
        }

        handles.push(std.events.on("screen", function () { navScreen = null; draw(); }));
        if (weekend && std.gate && std.gate.onStartPressed)
            handles.push(std.gate.onStartPressed(draw));
        if (data)
            handles.push(data.watch(["Weekend"], "currentStage", function (value) {
                stage = typeof value === "number" ? value : null;
                order = data.get(["Weekend"], "weekendStageOrder", null) || order;
                draw();
            }));
        if (weekend && std.game && std.game.require)
            patch = native.wrap(CONTINUE, "_ContinueButton", {
                when: function () { return !!words && !!button(picked, context()); },
                props: function (props, self) {
                    presses.take(self);
                    if (toParts(props))
                        return Object.assign(props, { label: Kit.model.gameText("Fit the parts") });
                    ["label", "subLabel"].forEach(function (k) { if (words[k]) props[k] = Kit.model.gameText(words[k]); });
                    if (words.disabled)
                        props.disabled = true;
                    props.rootClassName = Kit.cls(props.rootClassName, "f1m-wait-continue");
                    return props;
                }
            });
        function addTo(place, id, name, inner, box) {
            places[place] = native.wrap(id, name, {
                inner: inner,
                when: function () { return !!feed && feed.view.place === place; },
                render: function (tree) {
                    return Native.inside(tree, box, function (v) { return Native.append(v, std.h(Column, { key: "f1m-wait", place: place })); });
                }
            });
        }

        // `inside`: only the words in the game's own button, nothing added to its panels.
        if (weekend && !std.inside && std.game && std.game.require) {
            addTo("setup", SETUP_VIEW, "PreSessionView", true, "PreSessionView_infoPanel");
            addTo("overview", OVERVIEW_VIEW, "SessionOverviewContent", false, "SessionOverviewContent_right");
        }
        if (weekend && std.game && std.game.require) {
            native.wrap(TOAST_BOX, "NotificationContainer", {
                when: function (props, self) {
                    toastBox = self;
                    if (toast && !toast.wanted)
                        Promise.resolve().then(clearToast);
                    return false;
                }
            });
            std.game.require(TOASTS).then(function (m) {
                if (gone || !m || typeof m.show !== "function")
                    return;
                toasts = m;
                if (turn && turn.late) {
                    turn.late = false;
                    nudge();
                }
            }, function () { return null; });
        }
        if (weekend && std.game && std.game.require)
            Promise.all([std.game.require(NAVIGATION), std.game.require(SCREENS)]).then(function (m) {
                var change = m[0] && m[0].onChange;
                if (gone || !change || !change.add || !m[1] || !m[1].ScreenID)
                    return;
                nav = { change: change, names: m[1].ScreenID };
                change.add(onNavigate);
            }, function () { return null; });
        var unwatch = store.watch(pickState, take);
        take(pickState(store.get()));
        redrawWords = redrawButton;

        return function () {
            if (gone)
                return;
            gone = true;
            redrawWords = null;
            unwatch();
            clearTimeout(longTimer);
            clearTimeout(silentTimer);
            clearTimeout(clockTimer);
            clearTimeout(secondTimer);
            clearTimeout(startTimer);
            clearTimeout(keptTimer);
            clearTimeout(outTimer);
            clearTimeout(saidTimer);
            presses.give();
            if (turn)
                clearTimeout(turn.timer);
            turn = null;
            dropToast();
            lightsOut();
            handles.forEach(function (x) { if (x && x.remove) x.remove(); });
            native.remove();
            if (nav)
                nav.change.remove(onNavigate);
            if (line)
                line.remove();
            line = null;
            explains(false);
            if (releaseKit)
                releaseKit();
        };
    }

    function gateLeft(state) {
        var g = state && state.live && state.live.race && state.live.race.gate;
        return g && typeof g.wait_until_ms === "number" ? Math.max(0, Math.round((g.wait_until_ms - Date.now()) / 1000)) : null;
    }

    return {
        id: "waiting",
        model: {
            view: view, button: button, choice: choice, reminder: reminder, pickState: pickState, stageOf: stageOf, stageName: stageName, compare: compare, between: between,
            cannotRace: cannotRace, names: names, vote: vote, guestVote: guestVote, sessions: sessions, startMark: startMark, lightsFor: lightsFor, read: read, linkOnly: linkOnly, startSeen: startSeen, starting: starting, knockout: knockout,
            isSession: function (stage) { return !!STAGES[stage]; }
        },
        band: bandFlag,
        // Module options says on its page what the room link would.
        also: function (on) { explains(on, "options"); },
        joining: function (seconds) {
            joinsIn = seconds;
            if (redrawWords)
                redrawWords();
        },
        leaving: function (page) {
            leaving = page;
            if (redrawWords)
                redrawWords();
        },
        tellWith: tellWith,
        mount: mount
    };
});
