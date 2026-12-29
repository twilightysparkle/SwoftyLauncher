define([], function () {
    "use strict";

    var TOPICS_KEPT = 100;
    var EVENTS = ["notice", "topic"];
    var CHAT_SHOWN = 20;
    var CHAT_READ_MS = 2000;
    // A read that has no answer by then is given up, and the next one starts.
    var CHAT_LIMIT_MS = 16000;
    // The launcher needs a moment for its first look at the room. Longer than this and the player is told.
    var CHAT_SLOW_MS = 12000;
    var CHAT_SLOW = "The chat isn't coming through.";
    var CHAT_BODY_MAX = 300;
    var DAY_ANSWERS = ["keep_day", "go_back", "undo_back"];
    var RECENT_S = 10;
    var MOMENT_MS = 3500;
    var BUSY = "The last choice is still being sent.";
    var NOT_CONNECTED = "The room is not connected.";
    var REFUSED = "The room refused it.";

    function isObject(v) {
        return v !== null && typeof v === "object";
    }

    // A frozen copy of `next` that keeps every part of `prev` that is the same, so an unchanged part stays ===.
    function share(prev, next) {
        if (!isObject(next))
            return next;
        if (Object.isFrozen(next))
            return next;
        var list = Array.isArray(next);
        var match = isObject(prev) && Array.isArray(prev) === list;
        var keys = Object.keys(next);
        var same = match && Object.keys(prev).length === keys.length;
        var out = list ? [] : {};
        keys.forEach(function (k) {
            var had = match && Object.prototype.hasOwnProperty.call(prev, k);
            out[k] = share(had ? prev[k] : undefined, next[k]);
            if (!had || out[k] !== prev[k])
                same = false;
        });
        return same ? prev : Object.freeze(out);
    }

    function pick(selector) {
        if (typeof selector === "function")
            return selector;
        var path = String(selector || "").split(".").filter(Boolean);
        return function (state) {
            var v = state;
            for (var i = 0; i < path.length; i++) {
                if (v === null || v === undefined)
                    return undefined;
                v = v[path[i]];
            }
            return v;
        };
    }

    function list(v) {
        return Array.isArray(v) ? v : [];
    }

    function live(state) {
        return (state && state.room && state.live) || null;
    }

    function members(state) {
        var l = live(state);
        return l ? list(l.members) : [];
    }

    function member(state, id) {
        return members(state).filter(function (m) { return m.id === id; })[0] || null;
    }

    function me(state) {
        var l = live(state);
        return l ? member(state, l.me) : null;
    }

    function host(state) {
        return members(state).filter(function (m) { return m.host; })[0] || null;
    }

    function isHost(state) {
        var own = me(state);
        return own ? !!own.host : !!(state && state.room && state.room.host === true);
    }

    function isSpectator(state) {
        var own = me(state);
        return !!(own && own.spectator);
    }

    function hasTeam(m) {
        return !!m && typeof m.team === "number" && m.team > 0;
    }

    function teamName(state, id) {
        if (typeof id !== "number" || id < 1)
            return null;
        var room = (state && state.room) || {};
        if (room.team_names && room.team_names[id])
            return room.team_names[id];
        var seat = list(room.members).concat(list(room.open_seats)).filter(function (s) { return s.team === id; })[0];
        return (seat && seat.team_name) || (seat && !seat.user && seat.name) || "Team " + id;
    }

    function playerName(state, id) {
        var m = member(state, id);
        return (m && m.name) || "A player";
    }

    function byIds(state, ids) {
        var wanted = list(ids);
        return members(state).filter(function (m) { return wanted.indexOf(m.id) >= 0; });
    }

    function race(state) {
        var l = live(state);
        return (l && l.race) || null;
    }

    function gate(state) {
        var r = race(state);
        return (r && r.gate) || null;
    }

    function day(state) {
        var l = live(state);
        return (l && l.day) || null;
    }

    function waitingFor(state) {
        var g = gate(state);
        var d = day(state);
        return byIds(state, g ? g.waiting_for : d && d.waiting_for);
    }

    // The one thing the room is doing, in the order main.js decides it.
    function situation(state) {
        if (!state || (!state.bridge && !state.asked))
            return "no_launcher";
        if (!state.asked)
            return "asking";
        if (!state.room)
            return "no_room";
        if (state.link && state.link.state === "closed")
            return "closed";
        if (state.link && state.link.state === "down")
            return "reconnecting";
        var l = live(state);
        if (!l)
            return "no_career";
        if (l.host_left)
            return "host_left";
        if (l.not_live)
            return "not_live";
        if (l.paused)
            return "paused";
        if (gate(state))
            return "session_start";
        if (race(state) && race(state).session)
            return "session";
        var d = day(state);
        if (!d)
            return "idle";
        if (d.advancing)
            return "advancing";
        var own = me(state);
        return own && own.ready ? "ready" : "working";
    }

    function strikes(topics) {
        var out = {};
        list(topics).forEach(function (t) {
            var b = (t.topic === "racecontrol.decision" && t.body) || {};
            if (b.decision === "lap_deleted" && b.driver !== undefined && b.strikes !== undefined)
                out[String(b.driver)] = b.strikes;
        });
        return out;
    }

    function chatLines(doc) {
        return list(doc && doc.lines).slice(-CHAT_SHOWN);
    }

    function create(client, deps) {
        var opts = deps || {};
        var now = opts.now || function () { return Date.now(); };
        var warn = opts.log || function () { };
        var watchers = [];
        var listeners = { notice: [], topic: [] };
        var topics = [];
        var topicIds = {};
        var noticeIds = {};
        var roomCode = null;
        var chat = null;
        var chatOpen = 0;
        var chatRead = null;
        var chatAt = 0;
        var chatSince = 0;
        var entrants = null;
        var last = null;
        var depth = 0;
        var emitting = false;
        var again = false;
        var stopped = false;
        var originals = {};
        var state = null;

        function safely(what, fn) {
            try {
                return fn();
            } catch (e) {
                warn("room store: " + what + ": " + ((e && e.message) || e));
                return undefined;
            }
        }

        // old: from before now. first: it came with the room itself.
        function tell(name, value, old, first) {
            listeners[name].slice().forEach(function (fn) {
                safely(name + " listener", function () { fn(value, { old: old, first: !!first }); });
            });
        }

        function addTopics(found, old) {
            found.forEach(function (t) {
                if (!t || t.id === undefined || topicIds[t.id])
                    return;
                topicIds[t.id] = true;
                var kept = share(null, t);
                topics = topics.concat([kept]).slice(-TOPICS_KEPT);
                tell("topic", kept, old);
            });
        }

        function addNotices(old) {
            client.notices.slice().reverse().forEach(function (n) {
                if (noticeIds[n.id])
                    return;
                noticeIds[n.id] = true;
                tell("notice", share(null, n), old || now() / 1000 - n.at > RECENT_S, old);
            });
        }

        function snapshot() {
            var doc = client.doc;
            var room = (doc && doc.room) || null;
            var rc = client.rc;
            return {
                bridge: !!client.bridge,
                asked: !!doc,
                error: client.error || null,
                busy: client.busy || null,
                room: room,
                link: (doc && doc.link) || null,
                link_code: String((doc && doc.link_code) || ""),
                link_reason: String((doc && doc.link_reason) || ""),
                ui_off: String((doc && doc.ui_off) || ""),
                live: (room && doc.live) || null,
                transfer: (room && doc.transfer) || null,
                topics: topics,
                notices: client.notices,
                moment: client.moment || null,
                continued: client.continued || 0,
                standings: client.snap || null,
                recap: client.recap || null,
                launch: client.launch || null,
                chat: chat,
                racecontrol: {
                    queue: rc && rc.queue ? rc.queue() : [],
                    strikes: strikes(topics),
                    entrants: entrants
                }
            };
        }

        function changed() {
            var c = client;
            var r = c.recap;
            var mark = [c.doc, c.error, c.busy, c.moment, c.continued, c.snap, r, r && r.dismissed, c.rc,
                c.rc && c.rc.queue ? c.rc.queue() : null, c.notices.length, c.notices[0], topics, chat, entrants, c.launch];
            var same = !!last && mark.every(function (v, i) { return v === last[i]; });
            last = mark;
            return !same;
        }

        function refresh() {
            if (stopped || depth)
                return;
            if (emitting) {
                again = true;
                return;
            }
            var doc = client.doc;
            var code = doc && doc.room ? doc.room.code : null;
            if (doc && code !== roomCode) {
                topics = [];
                topicIds = {};
                entrants = null;
                chat = null;
                chatRead = null;
                chatSince = 0;
                roomCode = code;
                addTopics(docTopics(doc), true);
                addNotices(true);
            }
            if (!changed())
                return;
            var next = share(state, snapshot());
            if (next === state)
                return;
            state = next;
            emitting = true;
            watchers.slice().forEach(function (w) {
                if (!w.on)
                    return;
                var value = w.value;
                safely("selector", function () { value = share(w.value, w.select(state)); });
                if (value === w.value)
                    return;
                var before = w.value;
                w.value = value;
                safely("watcher", function () { w.fn(value, before); });
            });
            emitting = false;
            if (again) {
                again = false;
                refresh();
            }
        }

        function docTopics(doc) {
            return list(doc && doc.topics).concat(list(doc && doc.live && doc.live.topics));
        }

        function wrap(name, after) {
            var own = Object.prototype.hasOwnProperty.call(client, name);
            var original = client[name];
            if (typeof original !== "function")
                return;
            var wrapped = function () {
                depth += 1;
                var result;
                try {
                    result = original.apply(client, arguments);
                } finally {
                    depth -= 1;
                    if (name === "tick" && !stopped)
                        after();
                }
                if (after && name !== "tick" && !stopped)
                    after.apply(null, arguments);
                refresh();
                return result;
            };
            originals[name] = { own: own, fn: original, wrapped: wrapped };
            client[name] = wrapped;
        }

        function sameRoom(doc) {
            return !!(doc && doc.room && doc.room.code === roomCode);
        }

        wrap("take", function (doc) {
            if (sameRoom(doc))
                addTopics(docTopics(doc), false);
            if (sameRoom(client.doc))
                addNotices(false);
        });
        wrap("topic", function (t) {
            if (!depth && sameRoom(client.doc))
                addTopics([t], false);
        });
        wrap("notice", function () {
            if (!depth && sameRoom(client.doc))
                addNotices(false);
        });
        wrap("tick", function () {
            if (chatOpen && now() - chatAt >= CHAT_READ_MS)
                readChat();
        });

        function answer(ok, reason) {
            return ok ? { ok: true, reason: null } : { ok: false, reason: reason || REFUSED };
        }

        function send(name, body) {
            if (client.busy)
                return Promise.resolve(answer(false, BUSY));
            var sent = client.act(name, body);
            refresh();
            return sent.then(function (ok) {
                refresh();
                return answer(ok, client.error);
            }, function (e) {
                refresh();
                return answer(false, e && e.message);
            });
        }

        function online() {
            var std = client.std;
            return !!(client.socket && std && std.native && std.native.available);
        }

        // The room module writes any other decision into the career, and can't do that rightly yet. Every topic goes through here.
        function mayDecide(body) {
            return ["none", "warning", "lap_deleted"].indexOf(body && body.decision) >= 0;
        }

        // Nor can it copy designs or supply engines. An offer whose kind isn't known here isn't accepted either.
        function mayDeal(name, body) {
            var kind = body && body.kind;
            if (name === "deals.accept" || name === "deals.counter") {
                var now = store.get();
                var known = list(now.live && now.live.deals).concat(list(now.topics).filter(function (t) { return String(t.topic).indexOf("deals.") === 0; }).map(function (t) { return t.body; }))
                    .filter(function (d) { return d && body && d.id === body.id && d.kind; })[0];
                kind = known && known.kind;
            }
            else if (name !== "deals.offer")
                return true;
            return ["loan", "reserve_loan", "swap", "hire"].indexOf(kind) >= 0;
        }

        function topic(name, body) {
            if (!mayDeal(name, body))
                return Promise.resolve(answer(false, "This kind of offer isn't available yet."));
            if (name === "racecontrol.decision" && !mayDecide(body))
                return Promise.resolve(answer(false, "Penalties can't be given yet."));
            if (!online())
                return Promise.resolve(answer(false, NOT_CONNECTED));
            return client.socket.call("topic", { topic: name, body: body || {} }).then(function (r) {
                return answer(!!r && r.status === "ok", r && (r.reason || r.error));
            }, function (e) {
                return answer(false, e && e.message);
            });
        }

        function sentBy(result) {
            refresh();
            return Promise.resolve(result).then(function (r) {
                refresh();
                return answer(!(r && r.error), r && r.error);
            }, function (e) {
                return answer(false, e && e.message);
            });
        }

        function readChat() {
            if (stopped || (chatRead && now() - chatRead.at < CHAT_LIMIT_MS))
                return Promise.resolve(answer(false, BUSY));
            var mine = { at: now() };
            chatRead = mine;
            chatAt = mine.at;
            chatSince = chatSince || mine.at;
            var take = function (r) {
                // Another read took its place, or the room is another one.
                if (stopped || chatRead !== mine)
                    return answer(false, NOT_CONNECTED);
                chatRead = null;
                var error = r ? r.error : CHAT_SLOW;
                var doc = error ? null : r.doc;
                var ready = !!doc && doc.ready !== false;
                if (ready)
                    chatSince = 0;
                // What was read stays while the launcher starts over or doesn't answer.
                chat = share(chat, {
                    lines: ready || !chat || (doc && chatLines(doc).length) ? chatLines(doc) : chat.lines,
                    ready: ready || !!(chat && chat.ready),
                    error: error || (doc && doc.error) || (!ready && now() - chatSince >= CHAT_SLOW_MS ? CHAT_SLOW : null),
                    sending: !!(doc && doc.sending),
                    send_error: (doc && doc.send_error) || null
                });
                refresh();
                return answer(!error, error);
            };
            return client.xhr("GET", "/chat").then(take, function (e) { return take({ error: (e && e.message) || CHAT_SLOW }); });
        }

        // The player asks: whatever was under way is given up.
        function readChatAgain() {
            chatRead = null;
            chatSince = now();
            return readChat();
        }

        var act = Object.freeze({
            ready: function (args) {
                return send("ready", { ready: !args || args.ready !== false });
            },
            day: function (args) {
                var how = String((args && args.how) || "");
                return DAY_ANSWERS.indexOf(how) < 0 ? Promise.resolve(answer(false, "Choose a day.")) : send(how, {});
            },
            advance: function (args) {
                return send("advance", { without: list(args && args.without).slice() });
            },
            rate: function (args) {
                return send("rate", { rate: args && args.rate });
            },
            topic: function (args) {
                return topic(String((args && args.topic) || ""), args && args.body);
            },
            answerDeal: function (args) {
                var a = args || {};
                if (a.answer !== "accept" && a.answer !== "decline")
                    return Promise.resolve(answer(false, "Accept or decline the offer."));
                return topic("deals." + a.answer, { id: a.id });
            },
            report: function (args) {
                return topic("racecontrol.report", args);
            },
            decide: function (args) {
                var a = args || {};
                if (!client.rc || !online())
                    return Promise.resolve(answer(false, NOT_CONNECTED));
                return sentBy(client.rc.decide({ id: a.id, sender: a.sender }, a.decision, a.amount, a.text,
                    { race: a.race, driver: a.driver }));
            },
            command: function (args) {
                var a = args || {};
                if (!client.rc || !online())
                    return Promise.resolve(answer(false, NOT_CONNECTED));
                return sentBy(client.rc.command(a.command, { car: a.car, args: a.args }));
            },
            entrants: function () {
                if (!client.rc || !online())
                    return Promise.resolve(answer(false, NOT_CONNECTED));
                return client.rc.entrants().then(function (r) {
                    entrants = r;
                    refresh();
                    return answer(!!(r && r.entries && r.entries.length), "The room sent no drivers.");
                });
            },
            chat: function (args) {
                var body = String((args && args.body) || "").replace(/\s+/g, " ").trim().slice(0, CHAT_BODY_MAX);
                if (!body)
                    return Promise.resolve(answer(false, "Write something first."));
                return client.xhr("POST", "/chat", { body: body }).then(function (r) {
                    if (!r.error)
                        readChat();
                    return answer(!r.error, r.error);
                });
            },
            readChat: readChatAgain,
            dismissRecap: function () {
                if (client.recap)
                    client.recap.dismissed = true;
                refresh();
                return Promise.resolve(answer(!!client.recap, "There are no results."));
            }
        });

        var store = Object.freeze({
            act: act,
            get: function () { return state; },
            watch: function (selector, fn, options) {
                var w = { on: true, select: pick(selector), fn: fn, value: undefined };
                w.value = share(undefined, safely("selector", function () { return w.select(state); }));
                watchers.push(w);
                if (options && options.now)
                    safely("watcher", function () { fn(w.value, undefined); });
                return function () {
                    w.on = false;
                    watchers = watchers.filter(function (x) { return x !== w; });
                };
            },
            on: function (name, fn) {
                if (EVENTS.indexOf(name) < 0)
                    throw new Error("room store: there is no event " + name);
                listeners[name].push(fn);
                return function () {
                    listeners[name] = listeners[name].filter(function (x) { return x !== fn; });
                };
            },
            openChat: function () {
                var open = true;
                chatOpen += 1;
                readChat();
                return function () {
                    if (open)
                        chatOpen -= 1;
                    open = false;
                };
            },
            // When the launcher last said anything, even if it was the same as before.
            heardAt: function () {
                return client.docAt || 0;
            },
            advanceLeft: function () {
                var d = day(state);
                if (!d || typeof d.without_after_s !== "number")
                    return null;
                return Math.max(0, Math.round(d.without_after_s - (now() - (client.docAt || now())) / 1000));
            },
            gateLeft: function () {
                var g = gate(state);
                if (g && typeof g.wait_until_ms === "number")
                    return Math.max(0, Math.round((g.wait_until_ms - now()) / 1000));
                if (g && typeof g.wait_s === "number")
                    return Math.max(0, Math.round(g.wait_s - (now() - (client.docAt || now())) / 1000));
                return null;
            },
            momentOn: function () {
                return !!(state.moment && now() - state.moment.at < MOMENT_MS);
            },
            refresh: refresh,
            stop: function () {
                stopped = true;
                watchers = [];
                listeners = { notice: [], topic: [] };
                Object.keys(originals).forEach(function (name) {
                    var o = originals[name];
                    if (client[name] !== o.wrapped)
                        return;
                    if (o.own)
                        client[name] = o.fn;
                    else
                        delete client[name];
                });
            }
        });

        state = share(null, snapshot());
        refresh();
        return store;
    }

    return {
        id: "store",
        create: create,
        model: {
            share: share,
            pick: pick,
            live: live,
            members: members,
            member: member,
            me: me,
            host: host,
            isHost: isHost,
            isSpectator: isSpectator,
            hasTeam: hasTeam,
            teamName: teamName,
            playerName: playerName,
            byIds: byIds,
            race: race,
            gate: gate,
            day: day,
            waitingFor: waitingFor,
            situation: situation,
            strikes: strikes
        }
    };
});
