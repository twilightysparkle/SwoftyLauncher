define([], function () {
    "use strict";

    var ROOM = "room";
    var ALWAYS = "always";
    // Comes with the room and stays when the room goes.
    var STAYS = "stays";
    var SHARED = [{ id: "kit" }, { id: "motion", css: true }];
    var MODULES = [
        { id: "menu" },
        { id: "hub" },
        { id: "days" },
        // After days, whose words on the calendar strip it replaces.
        { id: "strip", css: false },
        { id: "nudge", css: false },
        { id: "targets", css: false },
        { id: "popups", css: false },
        { id: "deals" },
        { id: "inbox" },
        // Only its words in the game's own start button: its band and lights are not drawn.
        { id: "waiting", inside: true },
        { id: "options" },
        // After options, which reads the same page.
        { id: "again", css: false },
        // Its dialog stays off until it has been seen whole: without the game's dialog the line says it all.
        { id: "link", deny: ["dialogsModule", "DialogsModule"].map(function (m) { return "project/modules/" + m + "/components/HorizontalDialogBox"; }) },
        { id: "without" },
        { id: "chat" },
        { id: "live" },
        { id: "finish" },
        { id: "race" },
        { id: "season" },
        { id: "orders" },
        { id: "back" },
        { id: "tell", css: false },
        // After tell, whose queue of toasts it uses.
        { id: "parts", css: false },
        { id: "news", css: false },
        { id: "replay", css: false },
        { id: "keepteam", css: false },
        // After waiting, whose words in the same button it replaces.
        { id: "loadlock", css: false },
        // The game still has the room's career after the room.
        { id: "ownsaves", css: false, when: STAYS },
        { id: "here", css: false },
        { id: "together", css: false },
        { id: "pause", css: false },
        { id: "speed" },
        { id: "redflag", css: false },
        { id: "pitscreen", css: false },
        { id: "startwait" },
    ];
    // The parts of the old interface, and the screens that together replace each. One of them missing keeps the old part.
    var PLACES = {
        "strip.link": ["link"],
        notices: ["inbox"]
    };
    // What one screen draws inside another, while both are in.
    var JOINS = [];
    // The bottom centre of the race belongs to these, the first one on top. Only two are on screen at once.
    var STACK = { area: "weekend.bottom", order: ["chat", "orders", "live"], most: 2 };
    var LIFECYCLE = ["componentWillMount", "componentDidMount", "componentWillReceiveProps", "componentWillUpdate", "componentDidUpdate", "componentWillUnmount"];

    function define_(target, name, value) {
        Object.defineProperty(target, name, { value: value, enumerable: true, configurable: true });
    }

    function over(base, changes) {
        var out = Object.create(base || null);
        Object.keys(changes).forEach(function (name) { define_(out, name, changes[name]); });
        return out;
    }

    function offList(text) {
        return String(text || "").split(/[\s,]+/).filter(Boolean);
    }

    // The first module named in an error's stack, for a component the shared kit drew.
    function culprit(error, ids) {
        var found = null;
        String((error && error.stack) || "").replace(/\/mp\/([\w-]+)\.js/g, function (_, id) {
            if (!found && ids.indexOf(id) >= 0)
                found = id;
            return _;
        });
        return found;
    }

    function isClass(type) {
        return typeof type === "function" && !!type.prototype && typeof type.prototype.render === "function";
    }

    // Keeps the order of the mounts in STACK's area, hides those past the limit, and gives only the lowest one the
    // distance to the edge that each of them brings.
    function stacker(std) {
        var entries = [];
        var heard = null;

        function filled(el) {
            return !!el && !!el.children && el.children.length > 0;
        }

        function arrange() {
            var live = entries.filter(function (e) { return e.handle.element; }).sort(function (a, b) { return a.rank - b.rank; });
            var up = live.filter(function (e) { return filled(e.handle.element); });
            live.forEach(function (e, i) {
                var el = e.handle.element;
                var place = up.indexOf(e);
                var show = place < STACK.most ? "" : "none";
                var name = "swofty-mount" + (place >= 0 && place < Math.min(up.length, STACK.most) - 1 ? " f1m-mp-stack-up" : "");
                var next = live[i + 1] && live[i + 1].handle.element;
                if (next && el.parentNode && el.nextSibling !== next)
                    el.parentNode.insertBefore(el, next);
                if (el.style.display !== show)
                    el.style.display = show;
                if (el.className !== name)
                    el.className = name;
            });
        }

        return {
            add: function (id, area, handle) {
                var rank = STACK.order.indexOf(id);
                if (area !== STACK.area || rank < 0 || !handle)
                    return handle;
                var entry = { rank: rank, handle: handle };
                entries.push(entry);
                if (!heard && std.events)
                    heard = std.events.on("poll", arrange);
                arrange();
                return {
                    update: function (props) { handle.update(props); arrange(); },
                    remove: function () {
                        var i = entries.indexOf(entry);
                        if (i >= 0)
                            entries.splice(i, 1);
                        handle.remove();
                        arrange();
                        if (!entries.length && heard) {
                            heard.remove();
                            heard = null;
                        }
                    },
                    get element() { return handle.element; },
                };
            },
            arrange: arrange,
        };
    }

    // What a module takes from std: every handle is kept so leaving the room removes it, and an error in a render,
    // a timer or a listener reaches fail().
    function scope(std, fail, sheet, mounted, deny, inside, shows) {
        var handles = [];
        var types = typeof WeakMap === "function" ? new WeakMap() : null;
        var closed = false;

        function keep(handle) {
            if (!handle || typeof handle.remove !== "function")
                return handle;
            var gone = false;
            var stock = handle.remove;
            var entry = {
                remove: function () {
                    if (gone)
                        return;
                    gone = true;
                    var i = handles.indexOf(entry);
                    if (i >= 0)
                        handles.splice(i, 1);
                    stock.call(handle);
                },
            };
            if (closed) {
                stock.call(handle);
                gone = true;
            } else {
                handles.push(entry);
            }
            return over(handle, { remove: entry.remove });
        }

        function safe(where, fn) {
            if (typeof fn !== "function")
                return fn;
            return function () {
                if (closed)
                    return undefined;
                try {
                    return fn.apply(this, arguments);
                } catch (e) {
                    fail(where, e);
                    return undefined;
                }
            };
        }

        function guardType(type) {
            if (typeof type !== "function" || type.__f1mMpGuard || type.__swoftyGuard)
                return type;
            var hit = types ? types.get(type) : null;
            if (hit)
                return hit;
            var out;
            var name = type.displayName || type.name || "component";
            if (isClass(type)) {
                out = class extends type {
                    render() {
                        try {
                            return super.render.apply(this, arguments);
                        } catch (e) {
                            fail(name, e);
                            return null;
                        }
                    }
                };
                LIFECYCLE.forEach(function (step) {
                    if (typeof type.prototype[step] !== "function")
                        return;
                    define_(out.prototype, step, function () {
                        try {
                            return type.prototype[step].apply(this, arguments);
                        } catch (e) {
                            fail(name + " " + step, e);
                            return undefined;
                        }
                    });
                });
            } else {
                out = function () {
                    try {
                        return type.apply(this, arguments);
                    } catch (e) {
                        fail(name, e);
                        return null;
                    }
                };
                if (type.defaultProps)
                    out.defaultProps = type.defaultProps;
            }
            out.__f1mMpGuard = true;
            if (types)
                types.set(type, out);
            return out;
        }

        function listening(api) {
            if (!api || typeof api !== "object")
                return api;
            var changes = {};
            Object.keys(api).forEach(function (name) {
                if (!/^on([A-Z]|$)/.test(name) || typeof api[name] !== "function")
                    return;
                changes[name] = function () {
                    var args = Array.prototype.map.call(arguments, function (a) { return safe(name, a); });
                    return keep(api[name].apply(api, args));
                };
            });
            return over(api, changes);
        }

        function subscriber(owner, name, where) {
            return function () {
                var args = Array.prototype.map.call(arguments, function (a) { return safe(where, a); });
                return keep(owner[name].apply(owner, args));
            };
        }

        // shows(id): whether another of the room's screens is in, for a part that only stands in for it.
        var changes = { inside: !!inside, shows: shows || function () { return false; } };
        if (typeof std.h === "function") {
            var h = std.h;
            changes.h = function (type) {
                var args = Array.prototype.slice.call(arguments);
                args[0] = guardType(type);
                return h.apply(null, args);
            };
        }
        if (std.ui && std.ui.mount)
            changes.ui = over(std.ui, {
                mount: function (area, Component, props, opts) {
                    if (inside)
                        return { update: function () {}, remove: function () {}, element: null };
                    var handle = std.ui.mount(area, guardType(Component), props, opts);
                    return keep(mounted ? mounted(area, handle) : handle);
                },
            });
        if (std.events)
            changes.events = over(std.events, {
                on: subscriber(std.events, "on", "event"),
                once: subscriber(std.events, "once", "event"),
            });
        ["every", "after"].forEach(function (name) {
            if (typeof std[name] === "function")
                changes[name] = function (ms, fn) { return keep(std[name](ms, safe(name, fn))); };
        });
        // Escape for a page whose usual way out is missing, because this game version has no input module we know.
        changes.wayOut = function (isStuck, close) {
            var press = safe("Escape", function (e) {
                if (!e || e.keyCode !== 27 || !isStuck())
                    return;
                if (e.stopImmediatePropagation)
                    e.stopImmediatePropagation();
                close();
            });
            if (typeof window === "undefined" || !window.addEventListener)
                return keep({ remove: function () {} });
            window.addEventListener("keydown", press, true);
            return keep({ remove: function () { window.removeEventListener("keydown", press, true); } });
        };
        if (typeof std.css === "function")
            changes.css = function (path, own) { return path === sheet && !own ? { remove: function () {} } : keep(std.css(path)); };
        if (std.game) {
            var game = {};
            ["hide", "cssText"].forEach(function (name) {
                if (typeof std.game[name] === "function")
                    game[name] = function (a, b) { return keep(std.game[name](a, b)); };
            });
            if (deny && deny.length)
                ["require", "peek"].forEach(function (name) {
                    if (typeof std.game[name] !== "function")
                        return;
                    game[name] = function (id) {
                        if (deny.indexOf(id) < 0)
                            return std.game[name].apply(std.game, arguments);
                        return name === "peek" ? null : Promise.reject(new Error(id + " is switched off here"));
                    };
                });
            if (std.game.engine && std.game.engine.on)
                game.engine = over(std.game.engine, { on: subscriber(std.game.engine, "on", "engine") });
            if (std.game.data && std.game.data.watch)
                game.data = over(std.game.data, {
                    watch: subscriber(std.game.data, "watch", "data"),
                    watchChildren: subscriber(std.game.data, "watchChildren", "data"),
                });
            changes.game = over(std.game, game);
        }
        ["flow", "native", "race", "career", "gate"].forEach(function (name) {
            if (std[name])
                changes[name] = listening(std[name]);
        });

        function storeFor(store) {
            if (!store)
                return store;
            var tracked = {};
            ["watch", "on"].forEach(function (name) {
                if (typeof store[name] === "function")
                    tracked[name] = function (what, fn, opts) {
                        var kept = keep({ remove: store[name](safe("selector", what), safe(name, fn), opts) });
                        return kept.remove;
                    };
            });
            if (typeof store.openChat === "function")
                tracked.openChat = function () { return keep({ remove: store.openChat() }).remove; };
            return over(store, tracked);
        }

        return {
            std: over(std, changes),
            store: storeFor,
            open: function () { return handles.length; },
            close: function () {
                closed = true;
                handles.slice().reverse().forEach(function (entry) {
                    try { entry.remove(); } catch (e) { /* one handle must not keep the others */ }
                });
                handles = [];
            },
        };
    }

    function create(deps) {
        var std = deps.std;
        var log = deps.log || function () {};
        var timers = [];
        var defer = deps.defer || function (fn) {
            var timer = setTimeout(function () {
                timers.splice(timers.indexOf(timer), 1);
                fn();
            }, 0);
            timers.push(timer);
        };
        var list = (deps.modules || MODULES).map(function (m) {
            return { id: m.id, css: m.css !== false, on: m.on !== false, when: m.when || ROOM, deny: m.deny || null, inside: !!m.inside,
                state: "out", scope: null, undo: null, module: null, turn: 0 };
        });
        var stack = stacker(std);
        var inRoom = false;
        var stopped = false;
        var shared = deps.shared || SHARED;
        var places = deps.places || PLACES;
        var joins = (deps.joins || JOINS).map(function (j) { return { from: j.from, to: j.to, place: j.place, what: j.what, undo: null }; });
        var sharedState = "out";
        var sharedUndo = [];
        var kits = [];
        var common = scope(std, function (where, e) {
            var id = culprit(e, list.map(function (m) { return m.id; }));
            var m = list.filter(function (x) { return x.id === id; })[0];
            if (m)
                fail(m, m.turn, where, e);
            else
                log("mp: " + where + " failed: " + ((e && (e.stack || e.message)) || e));
        });

        // Kit draws with the std it was given last, so it gets the shared one back after every mount.
        function claim() {
            kits.forEach(function (k) {
                var before = k.undo;
                k.undo = k.use(common.std);
                if (before)
                    before();
            });
        }

        function bringShared() {
            var left = shared.length;
            sharedState = "loading";
            var done = function () {
                left -= 1;
                if (left > 0)
                    return;
                sharedState = "in";
                claim();
                sync();
            };
            if (!left) {
                left = 1;
                return done();
            }
            shared.forEach(function (part) {
                deps.load("./mp/" + part.id, function (found) {
                    if (part.css)
                        sharedUndo.push(std.css("mp/" + part.id + ".css"));
                    if (found && typeof found.use === "function")
                        kits.push({ use: found.use, undo: null });
                    if (found && typeof found.stop === "function" && std.events)
                        sharedUndo.push(std.events.on("screen", function () { found.stop(); }));
                    done();
                }, function (e) {
                    log("mp/" + part.id + " did not load: " + ((e && e.message) || e));
                    done();
                });
            });
        }

        function dropShared() {
            kits.forEach(function (k) { if (k.undo) k.undo(); });
            sharedUndo.forEach(function (sheet) { sheet.remove(); });
            kits = [];
            sharedUndo = [];
            sharedState = "out";
        }

        function switchedOn(m) {
            var list = offList(deps.off && deps.off());
            return list.indexOf(m.id) < 0 && (m.on || list.indexOf("+" + m.id) >= 0);
        }

        function shows(id) {
            return list.some(function (m) { return m.id === id && wanted(m); });
        }

        function wanted(m) {
            return !stopped && m.state !== "failed" && switchedOn(m) && (m.when === ALWAYS || inRoom || (m.when === STAYS && m.state !== "out"));
        }

        function unmount(m, state) {
            m.turn += 1;
            var undo = m.undo;
            var scoped = m.scope;
            m.undo = null;
            m.scope = null;
            m.state = state;
            if (undo)
                try { undo(); } catch (e) { log("mp/" + m.id + " did not remove itself cleanly: " + ((e && e.message) || e)); }
            if (scoped)
                scoped.close();
        }

        function fail(m, turn, where, error) {
            if (m.state === "failed" || m.turn !== turn)
                return;
            m.state = "failed";
            m.turn += 1;
            log("mp/" + m.id + " is off, " + where + " failed: " + ((error && (error.stack || error.message)) || error));
            defer(function () {
                unmount(m, "failed");
                sync();
            });
        }

        function start(m) {
            var turn = m.turn;
            m.scope = scope(std, function (where, e) { fail(m, turn, where, e); }, m.css ? "mp/" + m.id + ".css" : null,
                function (area, handle) { return stack.add(m.id, area, handle); }, m.deny, m.inside, shows);
            try {
                if (m.css)
                    m.scope.std.css("mp/" + m.id + ".css", true);
                var undo = m.module.mount(m.scope.std, m.scope.store(deps.store), deps.act);
                if (typeof undo !== "function")
                    throw new Error("mount gave no way to remove it");
                m.undo = undo;
                if (m.state !== "failed")
                    m.state = "in";
                connect();
            } catch (e) {
                fail(m, turn, "mount", e);
            }
            claim();
        }

        function bring(m) {
            if (m.module)
                return start(m);
            m.state = "loading";
            var turn = m.turn;
            deps.load("./mp/" + m.id, function (found) {
                if (m.turn !== turn)
                    return;
                if (!found || typeof found.mount !== "function")
                    return fail(m, turn, "load", new Error("the file has no mount"));
                m.module = found;
                start(m);
            }, function (e) { fail(m, turn, "load", e); });
        }

        function part(id) {
            var m = list.filter(function (x) { return x.id === id; })[0];
            return m && m.state === "in" ? m.module : null;
        }

        function connect() {
            // Link's line is quiet while the waiting band says it; no band when waiting is off or has failed.
            var link = part("link");
            var waiting = part("waiting");
            if (link && link.hear)
                link.hear((waiting && waiting.band) || null);
            var tell = part("tell");
            if (waiting && waiting.tellWith)
                waiting.tellWith((tell && tell.say) || null);
            if (tell && tell.bannerSays)
                tell.bannerSays(!!part("race"));
            var race = part("race");
            if (race && race.speedSays)
                race.speedSays(!!part("speed"));
            joins.forEach(function (j) {
                var from = part(j.from);
                var to = part(j.to);
                var on = !!(from && to && from[j.what] && to.fill);
                if (on && !j.undo)
                    j.undo = to.fill(j.place, function (el) {
                        var draw = common.std.preact.render;
                        draw(common.std.h(from[j.what], {}), el);
                        return function () { draw(null, el); };
                    });
                else if (!on && j.undo) {
                    j.undo();
                    j.undo = null;
                }
            });
        }

        function sync(room) {
            if (room !== undefined)
                inRoom = !!room;
            var any = list.some(wanted);
            if (any && sharedState === "out")
                return bringShared();
            if (sharedState === "loading")
                return;
            list.forEach(function (m) {
                var want = wanted(m);
                if (want && m.state === "out")
                    bring(m);
                else if (!want && (m.state === "in" || m.state === "loading"))
                    unmount(m, "out");
            });
            connect();
            if (!any && sharedState === "in" && !list.some(function (m) { return m.undo || m.scope; }))
                dropShared();
        }

        return {
            sync: sync,
            part: part,
            covers: function (place) {
                var needs = places[place] || [];
                return needs.length > 0 && needs.every(function (id) {
                    return list.some(function (m) { return m.id === id && m.state === "in"; });
                });
            },
            states: function () {
                var out = {};
                list.forEach(function (m) { out[m.id] = switchedOn(m) || m.state === "failed" ? m.state : "off"; });
                return out;
            },
            stop: function () {
                stopped = true;
                timers.splice(0).forEach(function (timer) { clearTimeout(timer); });
                list.forEach(function (m) { unmount(m, m.state === "failed" ? "failed" : "out"); });
                sync();
            },
        };
    }

    return { create: create, scope: scope, offList: offList, culprit: culprit, stacker: stacker, STACK: STACK, PLACES: PLACES, MODULES: MODULES, SHARED: SHARED };
});
