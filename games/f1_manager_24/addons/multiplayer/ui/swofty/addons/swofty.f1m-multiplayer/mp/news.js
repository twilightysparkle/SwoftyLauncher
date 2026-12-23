// What happens in the room, told by the game's own notifications: the room's notices, players who come, go or can't play,
// a slow connection, orders without an answer and room messages. One at a time, and what belongs together is one.
define(["./tell", "./note"], function (Tell, Note) {
    "use strict";

    var SERVICE = "project/utils/NotificationsService";
    var STATUS = { waiting: 0, live: 1, ready: 2, lost: 3 };
    // What comes within this time is joined before it is told.
    var JOIN_MS = 1200;
    var JOIN_MAX_MS = 4000;
    var OUT_MS = 1200;
    var TOPIC_MS = 1000;
    var AGAIN_MS = 60000;
    var WAITING_MAX = 12;
    // A view that opens tells what came while the game was loading, if the last one didn't.
    var LATE_S = 300;
    var ORDER_WAIT_MS = 15000;
    var ORDER_OLD_MS = 60000;
    var SLOW_MS = 300;
    var SLOW_FOR_MS = 20000;
    var SLOW_AGAIN_MS = 300000;

    // The letters the game's notification has in all three of its fonts.
    var LETTERS = /^(?:(?![\u00ac\u00ad\u00b5\u00be\u0108\u0109\u011c\u011d\u0124\u0125\u0132-\u0135\u0138\u013f\u0140\u0149\u015c\u015d\u017f])[\u0020-\u007e\u00a0-\u017f\u2013\u2014\u2018-\u201a\u201c-\u201e\u2022\u2026\u20ac])*$/;

    // last: only the newest of these counts. shownBy: the game's screen says it already.
    var KINDS = {
        member: { title: "Players", icon: "team" },
        info: { title: "The room", icon: "info" },
        host: { title: "The host", icon: "team", last: true, shownBy: function (live) { return !!live.host_left; } },
        paused: { title: "The room", icon: "team", last: true, shownBy: function (live) { return !!live.paused; } },
        parts: { title: "Parts needed", tone: "waiting", icon: "wrench" },
        addons: { title: "Room addons", icon: "info" },
        signing: { title: "Driver market", icon: "helmet" },
        deadline_near: { title: "Deadline", tone: "waiting", icon: "timer" },
        deadline: { title: "Deadline passed", tone: "waiting", icon: "timer" },
        blocked: { title: "Can't play live", tone: "lost", icon: "warningTriangle" },
        order_refused: { title: "Order refused", tone: "lost", icon: "cross", shownBy: inSession },
        stuck: { title: "The room is stuck", tone: "lost", icon: "warningTriangle", shownBy: function (live) { return inSession(live) || (!!live.older && !live.race && isHost(live)); } },
        host_edit: { title: "Your career changed", icon: "info" },
        career: { title: "Your career changed", icon: "info" },
        advanced: { title: "The room's day", icon: "timer", last: true, shownBy: isHost },
        deal: { title: "Trades", icon: "info" },
        race_control: { title: "Race control", tone: "waiting", icon: "penalty" },
        race: { title: "The race", icon: "info", shownBy: inSession }
    };
    var ORDERS = {
        car_setup: "Set-up", setup_submit: "Set-up", setup_update: "Set-up", setup_preview: "Set-up", setup_cancel: "Set-up", setup_best: "Set-up",
        run_plan: "Run plan", auto_stop: "Run plan", tyre_select: "Tyres", fuel_load: "Fuel load", quali_replace_part: "New parts",
        pace: "Pace", lift_coast: "Fuel mode", ers: "ERS", ers_overtake: "Battle assist", clear_air: "Clear air", kerbs: "Kerbs",
        defend: "Defending", attack: "Overtaking", team_orders: "Team order", pit_request: "Pit stop", pit_call_in: "Pit stop", pit_cancel: "Pit stop",
        delay_pit: "Pit stop timing", delay_pit_if_infront: "Pit stop timing", pit_on_sc: "Pit stop timing", pit_release: "Send out", retire: "Retire"
    };
    var DAY_COMMANDS = ["go_back", "keep_day", "undo_back"];

    function own(o, k) {
        return Object.prototype.hasOwnProperty.call(o, k) ? o[k] : undefined;
    }

    function list(v) {
        return Array.isArray(v) ? v : [];
    }

    function text(v) {
        return String(v === null || v === undefined ? "" : v).replace(/\s+/g, " ").trim();
    }

    function inSession(live) {
        return !!(live && live.race && live.race.session);
    }

    function meOf(live) {
        return list(live && live.members).filter(function (m) { return m.id === live.me; })[0] || null;
    }

    function isHost(live) {
        var me = meOf(live);
        return !!me && !!me.host;
    }

    // The room names an order as its code does.
    function plainOrder(said) {
        var m = /^The host's game refused your ([a-z_]+) order: (.*)$/.exec(said);
        if (!m)
            return said;
        var why = m[2].replace(/^car \d+: /, "");
        if (DAY_COMMANDS.indexOf(m[1]) >= 0)
            return "The day stays as it is: " + why;
        var car = /^car (\d+): /.exec(m[2]);
        var name = own(ORDERS, m[1]);
        return !name ? said : name + (car ? ", car " + (Number(car[1]) % 2 + 1) : "") + ": " + why;
    }

    // { group, title, text, tone, icon, last } for a room notice, or null when a screen says it already.
    function fromNotice(n, live) {
        var said = text(n && n.text);
        if (!said || !live)
            return null;
        var rule = own(KINDS, n.kind) || KINDS.info;
        if (rule.shownBy && rule.shownBy(live))
            return null;
        var me = meOf(live);
        if (n.kind === "parts" && me && me.name && said.indexOf(me.name + "'s car") === 0)
            said = "Your" + said.slice(String(me.name).length + 2).replace(" The session waits for " + me.name + ".", " The session waits for you.");
        return { group: String(n.kind), title: rule.title, text: plainOrder(said), tone: rule.tone || "live", icon: rule.icon, last: !!rule.last };
    }

    function player(m) {
        return { id: m.id, name: text(m.name) || "A player", here: m.connected !== false, blocked: typeof m.blocked === "string" ? m.blocked : "" };
    }

    function about(m, said, bad) {
        return { group: "player-" + m.id, title: "Players", text: m.name + " " + said, tone: bad ? "waiting" : "live", icon: "team", last: true };
    }

    // Who came, went, or can't play since the last look. This player and a host who left are the connection line's.
    function changes(before, live) {
        var had = {};
        var has = {};
        var out = [];
        list(before).forEach(function (m) { had[m.id] = m; });
        list(live && live.members).forEach(function (raw) {
            var m = player(raw);
            var old = had[m.id];
            has[m.id] = true;
            if (m.id === live.me)
                return;
            if (!old)
                out.push(about(m, "joined the room."));
            else if (!raw.host && old.here && !m.here)
                out.push(about(m, "lost the connection.", true));
            else if (!raw.host && !old.here && m.here)
                out.push(about(m, "is back."));
            else if (m.blocked && m.blocked !== old.blocked)
                out.push(about(m, "can't play: " + m.blocked.replace(/\.$/, "") + ".", true));
            else if (old.blocked && !m.blocked)
                out.push(about(m, "can play again."));
        });
        list(before).forEach(function (m) {
            if (!has[m.id] && m.id !== live.me)
                out.push(about(m, "left the room."));
        });
        return out;
    }

    // The player's orders that got no answer, each told once. `told` holds the ids that are done with.
    function unanswered(live, told, now) {
        var me = meOf(live);
        if (!me || me.host || me.spectator || live.host_left)
            return [];
        return list(live.race && live.race.orders).filter(function (o) {
            var at = Number(o.at) > 1e11 ? Number(o.at) : Number(o.at) * 1000;
            var age = now - at;
            if (o.state !== "sent" || own(told, o.id) || !own(ORDERS, o.command) || !(o.car >= 0) || !(age >= ORDER_WAIT_MS))
                return false;
            told[o.id] = true;
            return age < ORDER_OLD_MS;
        }).map(function (o) {
            return { group: "order-" + o.car + "-" + ORDERS[o.command], title: ORDERS[o.command] + ", car " + (o.car % 2 + 1), tone: "waiting", icon: "timer", last: true,
                text: "No answer from the host's game. Check it and give the order again if needed." };
        });
    }

    function createQueue() {
        var waiting = [];
        var told = {};

        function add(e, now) {
            var key = e.title + "|" + e.text;
            if (told[key] !== undefined && now - told[key] < AGAIN_MS && !e.count)
                return;
            var same = waiting.filter(function (w) { return w.group === e.group; });
            if (same.some(function (w) { return w.title === e.title && w.text === e.text && !e.count; }))
                return;
            var one = same[same.length - 1];
            if (one && e.last) {
                Object.assign(one, { title: e.title, text: e.text, tone: e.tone, icon: e.icon, at: now, count: e.count ? (one.count || 1) + e.count : 0 });
                return;
            }
            if (one && one.title === e.title && Note.pieces(one.title, one.text + " " + e.text).length < 2) {
                one.text += " " + e.text;
                one.at = now;
                return;
            }
            waiting.push(Object.assign({}, e, { at: now, first: now }));
            if (waiting.length > WAITING_MAX)
                waiting.shift();
        }

        // { show } for the next one, { wait } until it is ready, or null.
        function next(now) {
            var e = waiting[0];
            if (!e)
                return null;
            var left = Math.min(e.at + JOIN_MS, e.first + JOIN_MAX_MS) - now;
            if (left > 0)
                return { wait: left };
            waiting.shift();
            told[e.title + "|" + e.text] = now;
            return { show: e };
        }

        return { add: add, next: next, size: function () { return waiting.length; } };
    }

    // The host's choice for a session travels as an FIA topic with `weekend`. The session's own screens show it.
    function isChoice(n, topics) {
        return n.kind === "race_control" && list(topics).some(function (t) {
            return !!t && t.topic === "racecontrol.fia" && !!t.body && !!t.body.weekend && text(n.text) === text("FIA: " + text(t.body.text));
        });
    }

    // The game reads a text in square brackets as a key of its own texts, and one bracket alone as an error.
    function literal(said) {
        return String(said).normalize("NFC").replace(/\[/g, "(").replace(/\]/g, ")");
    }

    // The game's own notification has no letters for some names: those show as "A player".
    function shown(e) {
        var title = e.count > 1 ? e.title + ", " + e.count + " messages" : e.title;
        var said = literal(e.text);
        title = literal(title);
        return { title: LETTERS.test(title) ? title : e.group.indexOf("chat-") === 0 ? "Room message" : "The room",
            text: LETTERS.test(said) ? said : e.group.indexOf("chat-") === 0 ? "Read it on the room page in the launcher." : said.replace(/[^\u0020-\u007e\u00a0-\u00ab\u00c0-\u00ff]+/g, "?") };
    }

    function duration(said) {
        return Math.max(4000, Math.min(8000, 2000 + said.length * 50));
    }

    function muted(line, raw) {
        var all = [];
        try {
            all = JSON.parse(raw || "[]");
        } catch (e) {
            all = [];
        }
        return list(all).some(function (p) {
            return !!p && (p.id !== null && p.id !== undefined && line.member !== undefined ? p.id === line.member : p.name === line.name);
        });
    }

    function fromChat(line, live) {
        var me = meOf(live);
        var said = text(line && line.body);
        if (!said || !me || (line.member !== undefined && line.member !== null ? line.member === me.id : line.name === me.name))
            return null;
        if (line.system)
            return { group: "chat-system", title: "The room", text: said, tone: "live", icon: "info" };
        var name = text(line.name) || "A player";
        return { group: "chat-" + (line.member || name), title: name, text: said, tone: "live", icon: "radioWave01", last: true, count: 1 };
    }

    var current = null;

    function mount(std, store) {
        var view = std.screen && std.screen.view;
        if (view === "Frontend" || !std.game || typeof std.game.require !== "function")
            return function () { };
        var gone = false;
        var service = null;
        var queue = createQueue();
        var timer = null;
        var parts = [];
        var undo = [];
        var players = null;
        var orders = {};
        var slow = {};
        var lines = null;
        var code = null;

        // One of the room's own screens for the same thing.
        function hasOwn(id) {
            return !!(std.shows && std.shows(id));
        }

        function live() {
            var s = store.get();
            return (s && s.room && s.live) || null;
        }

        function later(ms) {
            clearTimeout(timer);
            timer = setTimeout(function () { timer = null; pump(); }, ms);
        }

        function out(e) {
            var say = shown(e);
            var all = Note.pieces(say.title, say.text);
            parts = [];
            var total = 0;
            all.forEach(function (part) {
                var ms = duration(part);
                var args = [Note.title(say.title), STATUS[e.tone], "img/icons/" + e.icon + ".svg", undefined, Note.description(std, part), { duration: ms }];
                var show = function () {
                    if (gone || (Tell && Tell.say && Tell.say(args)))
                        return;
                    try {
                        service.show.apply(service, args);
                    } catch (x) {
                        service = null;
                        std.log.warn("room news: the game's notification failed", x);
                    }
                };
                if (total)
                    parts.push(setTimeout(show, total));
                else
                    show();
                total += ms + OUT_MS;
            });
            return total;
        }

        function pump() {
            if (gone || timer || !service)
                return;
            var step = queue.next(Date.now());
            if (step)
                later(step.show ? out(step.show) : step.wait + 10);
        }

        function add(e) {
            if (!e || gone)
                return;
            queue.add(e, Date.now());
            pump();
        }

        function seen() {
            var m = /^(\S+) (\d+(?:\.\d+)?)$/.exec(String((std.option && std.option("news_seen", "")) || ""));
            return m && m[1] === code ? Number(m[2]) : null;
        }

        function remember(at) {
            if (!(at > (seen() || 0)) || typeof std.setOption !== "function")
                return;
            try {
                std.setOption("news_seen", code + " " + at);
            } catch (e) {
                std.log.warn("room news: what was told isn't kept", e);
            }
        }

        function notice(n, before) {
            var now = Date.now() / 1000;
            if (hasOwn("inbox") || !n)
                return;
            // One from before this view: told only when the last view of this room didn't.
            if (before) {
                var last = seen();
                if (last === null || !(n.at > last) || now - n.at > LATE_S)
                    return;
            }
            remember(n.at);
            if (n.kind !== "race_control")
                return add(fromNotice(n, live()));
            // Its topic can come right after it.
            var wait = std.after(TOPIC_MS, function () {
                if (!isChoice(n, store.get() && store.get().topics))
                    add(fromNotice(n, live()));
            });
            undo.push(function () { wait.remove(); });
        }

        function look(next) {
            if (!next)
                return;
            // The room's own line during a session names who comes and goes.
            if (players && !hasOwn("inbox") && !inSession(next))
                changes(players, next).forEach(add);
            players = list(next.members).map(player);
        }

        function tick() {
            var now = Date.now();
            var state = live();
            if (!state)
                return;
            if (!hasOwn("orders"))
                unanswered(state, orders, now).forEach(add);
            list(state.members).forEach(function (m) {
                var bad = m.id !== state.me && !m.host && m.connected !== false && Number(m.ping_ms) >= SLOW_MS;
                var s = slow[m.id] || (slow[m.id] = { since: 0, told: -SLOW_AGAIN_MS });
                if (!bad)
                    return void (s.since = 0);
                s.since = s.since || now;
                if (now - s.since < SLOW_FOR_MS || now - s.told < SLOW_AGAIN_MS)
                    return;
                s.told = now;
                add(about(player(m), "has a slow connection (" + Math.round(m.ping_ms) + " ms).", true));
            });
        }

        function chat(doc) {
            if (!doc || !doc.ready)
                return;
            var known = lines;
            lines = {};
            list(doc.lines).forEach(function (l) { lines[l.id] = true; });
            var state = live();
            if (!known || hasOwn("chat") || (inSession(state) && std.option && std.option("chat_live", true) === false))
                return;
            list(doc.lines).forEach(function (l) {
                if (!known[l.id] && !muted(l, std.option && std.option("chat_muted", "")))
                    add(fromChat(l, state));
            });
        }

        code = (store.get() && store.get().room && store.get().room.code) || "";
        std.game.require(SERVICE).then(function (m) {
            if (gone || !m || typeof m.show !== "function")
                return;
            service = m;
            pump();
        }, function () { return null; });
        list(store.get() && store.get().notices).slice().reverse().forEach(function (n) { notice(n, true); });
        // What comes from here on is new, however far this PC's clock is from the room's, unless another room brings it along.
        undo.push(store.on("notice", function (n, info) { notice(n, !!(info && info.first)); }));
        undo.push(store.watch("live", look, { now: true }));
        undo.push(store.watch("chat", chat, { now: true }));
        if (!hasOwn("chat"))
            undo.push(store.openChat());
        var ticking = std.every(1000, tick);
        undo.push(function () { ticking.remove(); });
        current = add;

        return function () {
            gone = true;
            clearTimeout(timer);
            parts.forEach(clearTimeout);
            undo.splice(0).forEach(function (f) { f(); });
            if (current === add)
                current = null;
        };
    }

    // For another addon's notification: { title, body, kind }. False when none can be shown.
    function show(o) {
        var said = text(o && o.body);
        if (!current || !(said || text(o && o.title)))
            return false;
        var bad = o.kind === "warn" || o.kind === "fia";
        current({ group: "addon-" + text(o.id), title: text(o.title) || (o.kind === "fia" ? "FIA" : "The room"), text: said, tone: bad ? "waiting" : "live",
            icon: o.kind === "fia" ? "FIA" : bad ? "warningTriangle" : "info", last: !!text(o.id) });
        return true;
    }

    return { id: "news", show: show, mount: mount, model: { fromNotice: fromNotice, fromChat: fromChat, changes: changes, unanswered: unanswered, createQueue: createQueue, shown: shown } };
});
