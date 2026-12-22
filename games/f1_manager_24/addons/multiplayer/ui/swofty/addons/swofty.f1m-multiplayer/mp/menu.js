define(["./kit", "./motion", "./native"], function (Kit, Motion, Native) {
    "use strict";

    var MODULES = {
        MainMenu: "project/modules/frontend/components/MainMenu",
        Continue: "project/modules/frontend/components/FrontendContinueButton",
        Saves: "project/modules/loadSave/LoadSaveUtil",
        Text: "common/core/Localisation"
    };
    var SAVES = ["Save", "Saves"];
    var SLOT = /^[A-Za-z0-9_-]{1,32}$/;
    var HEADING = 36;
    var FOOT = 72;
    var PLAY_AGAIN = "Close the game and press Play on the room page";

    function list(v) {
        return Array.isArray(v) ? v : [];
    }

    // The room may name its save by file. The game knows it by the name alone.
    function slotOf(state) {
        var file = String((state && ((state.room && state.room.slot) || (state.launch && state.launch.slot))) || "").split(/[\\/]/).pop().replace(/\.sav$/i, "");
        return SLOT.test(file) ? file : null;
    }

    function hasCareer(state) {
        var room = state.room;
        return !!(slotOf(state) || room.career || Number(room.version) > 0 || (state.live && state.live.day));
    }

    // A date as the game stores it: day, month and year are its fifth to seventh parts.
    function isoDay(date) {
        var y = date && Number(date[6]);
        var m = date && Number(date[5]);
        var d = date && Number(date[4]);
        if (!(y > 0 && m > 0 && d > 0))
            return null;
        return ("000" + y).slice(-4) + "-" + ("0" + m).slice(-2) + "-" + ("0" + d).slice(-2);
    }

    function teamName(room, id) {
        if (typeof id !== "number" || id < 1)
            return "No team yet";
        return (room.team_names && room.team_names[id]) || "Team " + id;
    }

    function condition(m) {
        if (m.spectator)
            return { tone: "idle", text: "Watching" };
        if (!m.connected)
            return { tone: "idle", text: "Away" };
        if (m.blocked || (m.live && list(m.live.missing).length))
            return { tone: "lost", text: "Can't play" };
        return m.ready ? { tone: "ready", text: "Ready" } : { tone: "text", text: "In the room" };
    }

    function people(state) {
        var room = state && state.room;
        if (!room)
            return [];
        var live = state.live;
        var gate = live && live.race && live.race.gate;
        var ids = list(gate ? gate.waiting_for : live && live.day && live.day.waiting_for);
        if (live && list(live.members).length)
            return live.members.filter(function (m) { return ids.indexOf(m.id) >= 0; })
                .concat(live.members.filter(function (m) { return ids.indexOf(m.id) < 0; })).map(function (m) {
                var c = condition(m);
                if (c.text === "In the room" && ids.indexOf(m.id) >= 0)
                    c = { tone: "text", text: gate ? "Setting up" : "Not ready" };
                return { id: String(m.id), name: m.name || "Player", team: m.team, teamName: m.spectator ? "" : teamName(room, m.team),
                    host: !!m.host, me: m.id === live.me, away: !m.connected, tone: c.tone, text: c.text };
            });
        return list(room.members).map(function (s) {
            return { id: String(s.user), name: s.name || "Player", team: s.team, teamName: teamName(room, s.team),
                host: !!s.host, me: s.user === room.user, away: false, tone: null, text: "" };
        });
    }

    function hostName(state) {
        var h = people(state).filter(function (p) { return p.host; })[0];
        return h ? h.name : "the host";
    }

    function isHost(state) {
        var me = people(state).filter(function (p) { return p.me; })[0];
        return me ? me.host : !!(state.room && state.room.host);
    }

    // What the room waits for, in one line and at most one more.
    function waits(state) {
        var link = state.link || {};
        var live = state.live;
        var host = isHost(state);
        if (link.state === "closed")
            return { tone: "lost", title: "The room is closed", text: "" };
        if (link.state === "down")
            return { tone: "warning", title: "Reconnecting to the room", text: "" };
        if (!live) {
            if (!hasCareer(state) && !host)
                return { tone: "waiting", title: "Waiting for " + hostName(state), text: "They start the career." };
            return { tone: "text", title: "The career isn't open yet", text: "" };
        }
        if (live.host_left)
            return { tone: "warning", title: hostName(state) + " left", text: "The room waits for them to come back." };
        if (live.paused)
            return { tone: "warning", title: "Waiting for " + (live.paused.name || "a player"), text: "Their game can't play the room yet." };
        if (live.not_live)
            return host ? { tone: "waiting", title: "Waiting for you", text: "Everyone plays once your career is open." }
                : { tone: "waiting", title: "Waiting for " + hostName(state), text: "Everyone plays once their career is open." };
        var gate = live.race && live.race.gate;
        if (live.race && live.race.session && !gate)
            return { tone: "live", title: live.race.session + " is running", text: "" };
        if (!gate && live.day && live.day.advancing)
            return { tone: "live", title: "The day is moving on", text: "" };
        var ids = list(gate ? gate.waiting_for : live.day && live.day.waiting_for);
        var who = list(live.members).filter(function (m) { return ids.indexOf(m.id) >= 0; });
        if (who.length) {
            var others = who.filter(function (m) { return m.id !== live.me; }).map(function (m) { return m.name; });
            return { tone: "waiting", title: "Waiting for " + Kit.names((others.length < who.length ? ["you"] : []).concat(others)), count: who.length,
                text: gate ? "Then the session starts." : "Then the day moves on." };
        }
        if (gate || live.day)
            return { tone: "ready", title: "Everyone is ready", text: "" };
        return { tone: "text", title: "The career isn't open yet", text: "" };
    }

    // The one thing this player can do now. `save` is what the game's own save list says about the room's save.
    function step(state, save, more) {
        var o = more || {};
        var host = isHost(state);
        var launch = state.launch || null;
        var create = !!(launch && launch.action === "create");
        var stay = function (tone, label, detail) { return { can: false, tone: tone, label: label, detail: detail || "" }; };
        if (state.link && state.link.state === "closed")
            return stay("lost", "Open or join the room again in the launcher");
        if (o.opening || (launch && (launch.state === "pending" || launch.state === "opening")))
            return stay("waiting", create ? "Starting the career" : "Opening the career");
        var failure = o.failure || (launch && launch.state === "failed" ? launch.why || "The career didn't open" : "");
        if (create && failure)
            return { can: !!o.canOpen, tone: "warning", label: o.canOpen ? "Try again" : PLAY_AGAIN, detail: failure };
        if (!hasCareer(state))
            return host ? stay("waiting", "Start the career from the room page in the launcher", "")
                : stay("waiting", "Wait for " + hostName(state) + " to start the career", "");
        if (save && save.found === false)
            return stay("warning", "Not in your saves", PLAY_AGAIN);
        var today = state.live && state.live.day && state.live.day.date;
        if (host && save && save.day && today && save.day < today)
            return stay("warning", "Behind the room", PLAY_AGAIN);
        var when = (save && save.label) || "";
        if (!o.canOpen)
            return stay("waiting", "Opens by itself", when);
        if (failure)
            return { can: true, tone: "warning", label: "Try again", detail: failure };
        return { can: true, tone: "ready", label: "Continue", detail: when };
    }

    function clip(text, most) {
        return text.length > most ? text.slice(0, most - 3).replace(/\s+$/, "") + "..." : text;
    }

    // The tile's second line, written like the game's own: parts with a dash between them.
    function foot(s) {
        return clip([s.label, s.detail].filter(Boolean).join(" - "), FOOT);
    }

    function heading(w) {
        return w.count > 1 && w.title.length > HEADING ? "Waiting for " + w.count + " players" : w.title;
    }

    function find(vnode, test, depth) {
        if (!vnode || typeof vnode !== "object" || depth > 12)
            return null;
        if (vnode.attributes && test(vnode.attributes))
            return vnode;
        var kids = list(vnode.children);
        for (var i = 0; i < kids.length; i++) {
            var hit = find(kids[i], test, depth + 1);
            if (hit)
                return hit;
        }
        return null;
    }

    function hasClass(attrs, key, name) {
        return typeof attrs[key] === "string" && (" " + attrs[key] + " ").indexOf(" " + name + " ") >= 0;
    }

    function byClass(tree, key, name) {
        return find(tree, function (a) { return hasClass(a, key, name); }, 0);
    }

    // The game's own Continue tile gets the room's content. The players take the place of the core's own Discord and video
    // parts, in the corner the core puts them. Nothing of the game's is added to, moved or covered.
    // All or nothing: a menu that isn't the known one stays as it is.
    function place(tree, parts) {
        var tile = byClass(tree, "className", "MainMenu_hasSaveButtonsBox");
        var corner = byClass(tree, "className", "MainMenu_bottomRightDisplay");
        var at = tile ? list(tile.children).findIndex(function (c) { return !!(c && c.attributes && c.attributes.saveContext); }) : -1;
        if (at < 0 || !corner)
            return tree;
        tree = Native.inside(tree, "MainMenu_hasSaveButtonsBox", function (v) {
            return Native.rebuild(v, v.attributes, v.children.map(function (c, n) {
                return n !== at ? c : Native.rebuild(c, Object.assign({}, c.attributes, parts.tile, { disabled: !!c.attributes.disabled || parts.tile.disabled }), c.children);
            }));
        });
        return Native.inside(tree, "MainMenu_bottomRightDisplay", function (v) {
            return Native.rebuild(v, v.attributes, [parts.players].concat(list(v.children).filter(function (c) {
                return !(c && c.attributes && hasClass(c.attributes, "className", "swofty-home"));
            })));
        });
    }

    function readSave(data, slot, m) {
        var out = { found: null, label: "", day: null, key: null };
        var at = function (key, prop) { return data.get(SAVES.concat(String(key)), prop); };
        if (!slot)
            return out;
        var keys = [slot].concat(list(data.children(SAVES, { prop: "slotName", limit: 64 })));
        var key = keys.filter(function (k) { return String(at(k, "slotName") || "") === slot; })[0];
        if (key === undefined) {
            out.found = keys.length > 1 ? false : null;
            return out;
        }
        out.found = true;
        out.day = isoDay(at(key, "day"));
        out.key = String(key);
        if (m.Saves && m.Text)
            out.label = String(m.Text.translate(m.Saves.getSaveDateAndTime(SAVES.concat(String(key)))) || "");
        return out;
    }

    function mount(std, store, act) {
        if (!std.screen || std.screen.view !== "Frontend" || !std.game || typeof std.game.require !== "function")
            return function () { };
        var h = Kit.h;
        var release = Kit.use(std);
        var off = false;
        var m = {};
        var native = Native.create(std);
        var wrapped = null;
        var tile = null;
        var known = null;
        var rows = {};
        var warned = false;
        var opening = false;
        var failure = "";
        var save = null;
        var subs = [];
        var canOpen = !!act && typeof act.openCareer === "function";

        function warn(what, e) {
            if (!warned)
                std.log.warn("multiplayer menu: " + what + (e ? ": " + ((e && e.message) || e) : ""));
            warned = true;
        }

        function read() {
            var state = store.get();
            try {
                save = readSave(std.game.data, slotOf(state), m);
            } catch (e) {
                save = null;
                warn("the game's save list can't be read", e);
            }
        }

        function now(state) {
            return step(state, save, { opening: opening, failure: failure, canOpen: canOpen });
        }

        function redraw() {
            if (wrapped)
                wrapped.redraw();
            if (tile)
                tile.redraw();
        }

        function open() {
            var state = store.get();
            if (off || opening || !state || !state.room || !now(state).can)
                return;
            opening = true;
            failure = "";
            redraw();
            var done = function (r) {
                opening = false;
                failure = r && r.ok ? "" : (r && r.reason) || "The career didn't open";
                if (!off)
                    redraw();
            };
            Promise.resolve().then(function () { return act.openCareer({ slot: slotOf(state) }); })
                .then(done, function (e) { done({ ok: false, reason: e && e.message }); });
        }

        function mine(state) {
            return people(state).filter(function (p) { return p.me; })[0];
        }

        function rowRef(id) {
            return rows[id] || (rows[id] = function (el) {
                if (!el || !known || known.indexOf(id) >= 0)
                    return;
                known.push(id);
                Motion.enter(el, "join");
            });
        }

        function row(p) {
            return h("div", { key: p.id, className: "f1m-menu-row", ref: rowRef(p.id) },
                h(Kit.TeamMark, { team: p.team, size: "s" }),
                h("div", { className: "f1m-menu-name" }, h(Kit.PlayerName, { name: p.name, me: p.me, host: p.host, away: p.away, size: "s" })),
                p.text ? h(Kit.State, { tone: p.tone, text: p.text }) : h(Kit.Text, { size: "s", dim: true }, p.teamName));
        }

        // In the frame of the game's news panel, as high as its rows, growing upwards from the corner.
        function players(state) {
            var all = people(state);
            var panel = h("div", { key: "f1m-menu-players", className: "f1m-menu-players" },
                h("div", { className: "Carousel_whiteBg" }),
                h("div", { className: "Carousel_contentBg" }),
                h("div", { className: "f1m-menu-list" },
                    h("div", { className: "CarouselContent_label f1m-menu-heading" }, heading(waits(state))),
                    all.map(row)));
            if (!known)
                known = all.map(function (p) { return p.id; });
            return panel;
        }

        function draw(tree) {
            var state = store.get();
            if (!state || !state.room || (state.link && state.link.state === "closed"))
                return tree;
            var s = now(state);
            var me = mine(state);
            var given = { disabled: !s.can, onSelect: s.can ? open : undefined, isAutoSave: true,
                f1mRoom: { foot: foot(s), code: String(state.room.code || ""), team: me && me.team > 0 ? me.team : 0, own: !!(save && save.found) } };
            if (save && save.key)
                given.saveContext = SAVES.concat(save.key);
            return place(tree, { tile: given, players: players(state) });
        }

        function words(tree, room) {
            var put = function (name, text, more) {
                tree = Native.inside(tree, name, function (v) {
                    return Native.rebuild(v, more ? Object.assign({}, v.attributes, { className: v.attributes.className + " " + more }) : v.attributes, text ? [text] : []);
                });
            };
            put("FrontendContinueButton_continue", "Multiplayer Career");
            put("FrontendContinueButton_saveDescr", room.foot, "f1m-menu-foot");
            put("FrontendContinueButton_autosave", room.code);
            return tree;
        }

        function start() {
            read();
            tile = native.wrap(MODULES.Continue, "FrontendContinueButton", {
                inner: true,
                when: function (props) { return !!props.f1mRoom; },
                state: function (state, self) {
                    var room = self.props.f1mRoom;
                    state.saveDateAndTime = "";
                    if (room.team && (!room.own || state.teamID !== room.team)) {
                        state.teamID = room.team;
                        state.customTeamLogo = "";
                    }
                    return state;
                },
                render: function (tree, at) { return words(tree, at.props.f1mRoom); }
            });
            wrapped = native.wrap(MODULES.MainMenu, "MainMenu", {
                inner: true,
                // Without any save the game has no Continue tile. The room then gets the layout the game uses with one.
                state: function (state) {
                    var now = store.get();
                    if (now && now.room && !state.currentSaveCtx)
                        state.currentSaveCtx = SAVES;
                    return state;
                },
                render: draw
            });
            var watched = std.game.data.watch(SAVES, "continueSlotName", function () {
                read();
                redraw();
            }, { immediate: false });
            subs.push(function () { watched.remove(); });
            subs.push(store.watch(slotOf, function () {
                failure = "";
                read();
                redraw();
            }));
            subs.push(store.watch(function (s) {
                return s && s.room ? JSON.stringify([s.room.code, now(s), people(s), waits(s)]) : null;
            }, redraw));
            redraw();
            // The team logos are the game's and may load after the first drawing.
            Kit.ready().then(function () {
                if (!off)
                    redraw();
            });
        }

        var ids = Object.keys(MODULES);
        Promise.all(ids.map(function (id) { return std.game.require(MODULES[id]); })).then(function (loaded) {
            if (off)
                return;
            ids.forEach(function (id, i) { m[id] = loaded[i]; });
            if (!m.MainMenu || !m.MainMenu.MainMenu || !m.Continue || !m.Continue.FrontendContinueButton)
                return warn("this version's main menu isn't the known one");
            start();
        }).then(null, function (e) { warn("it can't start", e); });

        return function () {
            if (off)
                return;
            off = true;
            subs.forEach(function (stop) { stop(); });
            subs = [];
            native.remove();
            release();
        };
    }

    return {
        id: "menu",
        model: { slotOf: slotOf, isoDay: isoDay, people: people, waits: waits, step: step, foot: foot, heading: heading, place: place, readSave: readSave },
        mount: mount
    };
});
