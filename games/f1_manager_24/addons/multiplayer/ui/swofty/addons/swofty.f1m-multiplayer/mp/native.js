// Puts multiplayer into the game's own components: wraps what a stock component is given (props) or draws (render),
// falls back to the game's own drawing when a wrap fails, and takes every trace out again. A class keeps its type and its
// mounted instances, so nothing remounts and no focus or animation is lost.
define([], function () {
    "use strict";

    var STRIKES = 3;
    var MANY = 64;
    var DIALOG_LAYER = 11;
    var SAVING_LAYER = 2;
    // Up for as long as the page is, unless the game says that no tutorial is on.
    var TUTORIAL_LAYER = 9;
    var TUTORIAL_SHOWS = ["TutorialComms_root", "HelpScreen_root"];
    var FOCUSABLE = / \((Focusable|TutorialComponent)\)$/;
    var OWN_RENDER = / \(DataStoreComponent\)$/;
    var NAV = {
        Frontend: { nav: "project/utils/FrontendNavigation", ids: "project/data/FrontendScreens" },
        TeamManagement: { nav: "project/utils/TeamManagementNavigation", ids: "project/data/TeamScreens" },
        RaceWeekend: { nav: "project/utils/RaceWeekendNavigation", ids: "project/data/RaceWeekendScreens" },
    };

    var records = [];
    var pendingScan = null;

    function copy(a, b) {
        return Object.assign({}, a, b || {});
    }

    // Vnodes are never changed in place: the game keeps some and draws them again, and every childless element of its
    // Preact shares one children array.
    function rebuild(vnode, attributes, children) {
        return copy(vnode, { attributes: attributes, children: children });
    }

    function isVnode(v) {
        return !!v && typeof v === "object" && !Array.isArray(v) && v.nodeName !== undefined;
    }

    function kids(vnode) {
        return vnode.children ? Array.prototype.slice.call(vnode.children) : [];
    }

    function classesOf(vnode) {
        var a = (isVnode(vnode) && vnode.attributes) || {};
        return (String(a.className || "") + " " + String(a.rootClassName || "")).split(/\s+/).filter(Boolean);
    }

    function hasClass(vnode, name) {
        return classesOf(vnode).indexOf(name) >= 0;
    }

    function append(vnode, child) {
        return isVnode(vnode) && child ? rebuild(vnode, vnode.attributes, kids(vnode).concat([child])) : vnode;
    }

    function addClass(vnode, name) {
        if (!isVnode(vnode) || !name)
            return vnode;
        var key = typeof vnode.nodeName === "string" ? "className" : "rootClassName";
        var a = vnode.attributes || {};
        var add = {};
        add[key] = (a[key] ? a[key] + " " : "") + name;
        return rebuild(vnode, copy(a, add), vnode.children);
    }

    // The tree with fn applied to the first element that has the class. The same tree comes back when there is none.
    function inside(vnode, name, fn) {
        if (!isVnode(vnode))
            return vnode;
        if (hasClass(vnode, name))
            return fn(vnode) || vnode;
        var list = kids(vnode);
        for (var i = 0; i < list.length; i++) {
            var next = inside(list[i], name, fn);
            if (next !== list[i]) {
                list[i] = next;
                return rebuild(vnode, vnode.attributes, list);
            }
        }
        return vnode;
    }

    function find(vnode, name) {
        var hit = null;
        inside(vnode, name, function (v) { hit = v; return v; });
        return hit;
    }

    function unmounted(c) {
        return c._disable === true && !c.base;
    }

    function prune(rec) {
        rec.live = rec.live.filter(function (c) { return !unmounted(c); });
        rec.room = Math.max(MANY, rec.live.length * 2);
    }

    function seen(rec, c) {
        if (rec.live.indexOf(c) >= 0)
            return;
        rec.live.push(c);
        if (rec.live.length > rec.room)
            prune(rec);
    }

    function redrawAll(rec) {
        prune(rec);
        rec.live.slice().forEach(function (c) {
            try {
                if (typeof c.enqueueForceUpdate === "function")
                    c.enqueueForceUpdate();
                else
                    c.forceUpdate();
            } catch (e) {
                return;
            }
        });
    }

    function force(c) {
        try {
            if (!unmounted(c))
                c.forceUpdate();
        } catch (e) {
            return;
        }
    }

    // The game's Preact doesn't see a prop that is only missing now, so taking a wrap out draws everything below it anew.
    function restoreAll(rec) {
        prune(rec);
        rec.live.slice().forEach(function (top) {
            var list = [];
            var chain = function (c) {
                for (var deep = 0; c && deep < 60; c = c._component, deep++)
                    if (list.indexOf(c) < 0)
                        list.push(c);
            };
            chain(top);
            var below = top.base && top.base.getElementsByTagName ? top.base.getElementsByTagName("*") : [];
            for (var i = 0; i < below.length; i++)
                chain(below[i]._component);
            list.forEach(force);
        });
    }

    function strike(patch, e) {
        patch.strikes += 1;
        if (patch.strikes === 1)
            patch.say("the wrap of " + patch.name + " failed, showing the game's own", e);
        if (patch.strikes >= STRIKES)
            patch.off = true;
    }

    function runs(patch, props, self) {
        if (patch.off)
            return false;
        if (!patch.when)
            return true;
        try {
            return !!patch.when(props, self);
        } catch (e) {
            strike(patch, e);
            return false;
        }
    }

    function draw(rec, self, props, state, context) {
        var stock = rec.stock;
        seen(rec, self);
        var active = rec.patches.filter(function (p) { return runs(p, props || {}, self); });
        var given = props;
        var next = props;
        var changed = [];
        active.forEach(function (p) {
            if (!p.props)
                return;
            try {
                var r = p.props(copy(next), self);
                if (r && typeof r === "object") {
                    next = r;
                    changed.push(p);
                }
            } catch (e) {
                strike(p, e);
            }
        });
        var shown = state;
        active.forEach(function (p) {
            if (!p.state)
                return;
            try {
                shown = p.state(copy(shown), self) || shown;
                if (changed.indexOf(p) < 0)
                    changed.push(p);
            } catch (e) {
                strike(p, e);
            }
        });
        var blank = false;
        Object.keys(next || {}).forEach(function (k) {
            if (next !== given && !(k in (given || {})))
                rec.added[k] = true;
        });
        Object.keys(rec.added).forEach(function (k) {
            if (k in (next || {}))
                return;
            if (!blank && next === given)
                next = copy(given);
            blank = true;
            next[k] = undefined;
        });
        var out;
        if (next === given && shown === state) {
            out = stock.call(self, given, state, context);
        } else {
            // The game reads this.state in some of its drawing too.
            var kept = self.state;
            var restore = function (used) {
                self.props = given;
                if (self.state === used)
                    self.state = kept;
            };
            var drawn = shown;
            self.props = next;
            if (shown !== state)
                self.state = shown;
            try {
                out = stock.call(self, next, shown, context);
            } catch (e) {
                restore(drawn);
                next = given;
                shown = state;
                out = stock.call(self, given, state, context);
                changed.forEach(function (p) { strike(p, e); });
            } finally {
                restore(drawn);
            }
        }
        active.forEach(function (p) {
            if (!p.render || p.off)
                return;
            try {
                var r = p.render(out, { props: next || {}, state: shown || {}, self: self, h: p.h });
                if (Array.isArray(r))
                    throw new Error("a component draws one element, not a list");
                if (r !== undefined)
                    out = r;
            } catch (e) {
                strike(p, e);
            }
        });
        return out;
    }

    function recordOf(Class) {
        for (var i = 0; i < records.length; i++)
            if (records[i].Class === Class)
                return records[i];
        return null;
    }

    function attach(Class) {
        var rec = recordOf(Class);
        if (rec)
            return rec;
        var proto = Class.prototype;
        rec = { Class: Class, stock: proto.render, own: Object.prototype.hasOwnProperty.call(proto, "render"), patches: [], added: {}, live: [], room: MANY, ours: null };
        rec.ours = function (props, state, context) {
            if (!rec.patches.length)
                return rec.stock.call(this, props, state, context);
            return draw(rec, this, props, state, context);
        };
        // The core marks what it wrapped on the function itself, and wraps again when the mark is gone.
        Object.assign(rec.ours, rec.stock);
        proto.render = rec.ours;
        records.push(rec);
        return rec;
    }

    // Someone who wrapped after us still calls ours, which then only passes through; the record stays for the next wrap.
    function detach(rec) {
        var proto = rec.Class.prototype;
        if (rec.patches.length || proto.render !== rec.ours)
            return;
        if (rec.own)
            proto.render = rec.stock;
        else
            delete proto.render;
        records.splice(records.indexOf(rec), 1);
    }

    // Finds the instances that were on screen before the wrap. One walk serves every wrap of the same moment.
    function scan() {
        if (pendingScan)
            return pendingScan;
        pendingScan = Promise.resolve().then(function () {
            pendingScan = null;
            if (typeof document === "undefined" || !document.getElementsByTagName)
                return;
            var all = document.getElementsByTagName("*");
            for (var i = 0; i < all.length; i++) {
                for (var c = all[i]._component, deep = 0; c && deep < 60; c = c._component, deep++) {
                    for (var K = c.constructor; patchable(K); K = Object.getPrototypeOf(K)) {
                        var rec = recordOf(K);
                        if (rec)
                            seen(rec, c);
                    }
                }
            }
        });
        return pendingScan;
    }

    function patchable(Class) {
        return typeof Class === "function" && !!Class.prototype && typeof Class.prototype.render === "function";
    }

    // A DataStoreComponent gives each instance its own render, which calls the class it extends: that one can be wrapped.
    function drawing(Class) {
        while (patchable(Class) && OWN_RENDER.test(String(Class.name)))
            Class = Object.getPrototypeOf(Class);
        return Class;
    }

    // The private class behind a Focusable.decorate() export. Its render only passes the props on, so it is safe to ask.
    function peel(Class) {
        for (var deep = 0; deep < 4 && patchable(Class) && FOCUSABLE.test(String(Class.name)); deep++) {
            var rec = recordOf(Class);
            var v = (rec ? rec.stock : Class.prototype.render).call({ state: {}, props: {} }, {}, {});
            if (!v || !patchable(v.nodeName))
                return null;
            Class = v.nodeName;
        }
        return Class;
    }

    // The tutorial's layer is up with nothing in it while the tutorial has nothing to say.
    function speaks(layer) {
        return TUTORIAL_SHOWS.some(function (name) { return layer.getElementsByClassName(name).length > 0; });
    }

    // The layer of the game's sim speed sign. It has no priority and stays on the race screen, with nothing to see, after the
    // first pause or change of speed.
    var SPEED_SIGN = "SimSpeedDisplay_root";

    function layers() {
        if (typeof document === "undefined" || !document.getElementsByClassName)
            return [];
        var box = document.getElementsByClassName("LayerCollection")[0];
        return Array.prototype.slice.call((box && box.children) || []);
    }

    // Null for a layer without one, which the game puts over every other: its drop-downs and popups among them.
    function priority(layer) {
        var said = layer.getAttribute("layerPriority");
        return said === null || said === "" ? null : Number(said);
    }

    // Whether this layer is something of the game at `limit` or over it. One without a priority is, whatever it holds: only
    // the speed sign's is known to be nothing.
    function over(layer, limit) {
        if (layer.classList && layer.classList.contains(SPEED_SIGN))
            return false;
        var p = priority(layer);
        if (p === TUTORIAL_LAYER)
            return p <= limit && speaks(layer);
        return p === null || p <= limit;
    }

    function layerOpen(limit) {
        return layers().some(function (layer) { return over(layer, limit); });
    }

    // The first menu, dialog or help page of the game that lies over the screen, or null. The line it shows while it saves
    // is none.
    function cover() {
        return layers().filter(function (layer) { return over(layer, DIALOG_LAYER) && priority(layer) !== SAVING_LAYER; })[0] || null;
    }

    function covered() {
        return !!cover();
    }

    // A layer by the game's own class names and its priority, for a log.
    function named(layer) {
        var own = function (element) {
            return String((element && element.className) || "").split(/\s+/).filter(function (c) { return c && c.indexOf("Layer_") !== 0; })[0];
        };
        var name = own(layer) || Array.prototype.map.call(layer.children || [], own).filter(Boolean)[0] || "with no class";
        var p = priority(layer);
        return "layer " + name.slice(0, 60) + ", priority " + (p === null ? "none" : p);
    }

    function create(std) {
        var handles = [];
        var closed = false;

        function say(text, e) {
            try {
                std.log.warn("native: " + text, e);
            } catch (x) {
                return;
            }
        }

        function hold(handle) {
            handles.push(handle);
            return handle;
        }

        function letGo(handle) {
            var i = handles.indexOf(handle);
            if (i >= 0)
                handles.splice(i, 1);
        }

        // spec: { inner, when(props, self), props(props, self) -> props, state(state, self) -> state, render(vnode, { props, state, self, h }) -> vnode }
        function wrap(id, name, spec) {
            var rec = null;
            var gone = closed;
            var patch = { name: id + "." + name, when: spec.when, props: spec.props, state: spec.state, render: spec.render, h: std.h, strikes: 0, off: false, say: say };
            var handle = {
                ready: null,
                redraw: function () {
                    if (rec && !gone && !patch.off)
                        redrawAll(rec);
                },
                state: function () {
                    return gone ? "removed" : patch.off ? "failed" : rec ? "on" : "waiting";
                },
                remove: function () {
                    if (gone)
                        return;
                    gone = true;
                    letGo(handle);
                    if (!rec)
                        return;
                    rec.patches.splice(rec.patches.indexOf(patch), 1);
                    detach(rec);
                    restoreAll(rec);
                },
            };
            handle.ready = Promise.resolve(gone ? null : std.game.require(id)).then(function (mod) {
                if (gone)
                    return false;
                var Class = mod && mod[name];
                if (Class && spec.inner)
                    Class = peel(Class);
                Class = drawing(Class);
                if (!patchable(Class)) {
                    say("there is no component " + patch.name + " in this game version");
                    patch.off = true;
                    return false;
                }
                rec = attach(Class);
                rec.patches.push(patch);
                return scan().then(function () {
                    if (gone)
                        return false;
                    redrawAll(rec);
                    return true;
                });
            }).then(null, function (e) {
                say("cannot wrap " + patch.name, e);
                patch.off = true;
                return false;
            });
            return closed ? handle : hold(handle);
        }

        // Calls fn({ view, id, name, previous }) now and at every change of the game's screen in this view.
        function watchScreen(fn) {
            var def = NAV[std.screen && std.screen.view];
            var gone = closed;
            var nav = null;
            var names = {};
            var last = null;
            var tell = function (id) {
                var now = { view: std.screen.view, id: id, name: names[id] || "", previous: last };
                last = now.name;
                try {
                    fn(now);
                } catch (e) {
                    say("a screen watcher failed", e);
                }
            };
            var heard = function (request) {
                if (!gone && request)
                    tell(request.screenID);
            };
            var handle = {
                ready: null,
                remove: function () {
                    if (gone)
                        return;
                    gone = true;
                    letGo(handle);
                    if (nav)
                        nav.onChange.remove(heard);
                },
            };
            handle.ready = !def || gone ? Promise.resolve(false) : Promise.all([std.game.require(def.nav), std.game.require(def.ids)]).then(function (m) {
                if (gone || !m[0] || !m[0].onChange || !m[1])
                    return false;
                nav = m[0];
                names = m[1].ScreenID || {};
                nav.onChange.add(heard);
                tell(nav.get());
                return true;
            }).then(null, function (e) {
                say("cannot watch the game's screens", e);
                return false;
            });
            return closed ? handle : hold(handle);
        }

        return {
            wrap: wrap,
            watchScreen: watchScreen,
            dialogOpen: function () { return layerOpen(DIALOG_LAYER); },
            remove: function () {
                closed = true;
                handles.slice().forEach(function (x) { x.remove(); });
            },
        };
    }

    // Takes the press of the game's own buttons, which answer a click and a key through their onSelect and read what to do
    // from the screen above them. `instead` gives what a press does now, or null to leave it to the game.
    function presses(instead) {
        var taken = [];
        return {
            take: function (button) {
                if (!button || typeof button.onSelect !== "function" || taken.some(function (t) { return t.button === button; }))
                    return;
                taken = taken.filter(function (t) { return !unmounted(t.button); });
                var stock = button.onSelect;
                var ours = function () {
                    var act = instead ? instead(button) : null;
                    return act ? act() : stock.apply(button, arguments);
                };
                button.onSelect = ours;
                taken.push({ button: button, ours: ours });
            },
            give: function () {
                instead = null;
                taken.splice(0).forEach(function (t) {
                    if (t.button.onSelect === t.ours)
                        delete t.button.onSelect;
                });
            }
        };
    }

    return {
        id: "native",
        create: create,
        presses: presses,
        covered: covered,
        cover: cover,
        named: named,
        rebuild: rebuild,
        append: append,
        addClass: addClass,
        inside: inside,
        find: find,
        hasClass: hasClass,
        wrapped: function () { return records.map(function (r) { return { name: r.Class.name, patches: r.patches.length, live: r.live.length }; }); },
    };
});
