// The host's game makes its pop-ups only for its own player's team. A guest gets the ones its own team would have had
// from the room, once the career those days led to is in, drawn by the game itself.
define(["./native"], function (Native) {
    "use strict";

    var DIALOGS = "project/modules/fanfareModule/FanfareDialogsModule";
    var DATA = "common/core/DataStore";
    var RATING = 9;
    var OWN = "own";
    // How long the game may take to have the data of the career that just came.
    var AGAIN_MS = 1000;
    var TRIES = 10;
    // The kinds we know the room's numbers for, with where the game's data has what each is about.
    var KINDS = {
        0: design,
        1: design,
        2: design,
        4: building,
        5: building,
        6: building,
        9: function (p) { return [["Staff", String(p.about), "PerformanceRating"], "val"]; }
    };

    function design(p) {
        return [["Parts", "Types", String(p.about), "Designs", String(p.sub)], "nameShort"];
    }

    function building(p) {
        return [["Buildings", String(p.about)], "buildingName"];
    }

    function known(p) {
        return !!p && typeof p.id === "string" && typeof p.about === "number" && typeof p.sub === "number" && Object.prototype.hasOwnProperty.call(KINDS, p.type) && (p.type !== RATING || (typeof p.rating === "number" && p.sub !== 0));
    }

    function select(state) {
        var live = state && state.room && state.live;
        if (!live)
            return null;
        return {
            busy: !!live.race || !!live.days || (state.link && state.link.state) === "closed",
            list: (Array.isArray(live.popups) ? live.popups : []).filter(known).map(function (p) {
                return { id: p.id, type: p.type, about: p.about, sub: p.sub, rating: p.type === RATING ? p.rating : null };
            })
        };
    }

    function mount(std, store, act) {
        if (!std.screen || std.screen.view !== "TeamManagement" || !std.game || typeof std.game.require !== "function" || !act || typeof act.popup !== "function")
            return function () { };
        var gone = false;
        var native = Native.create(std);
        var data = null;
        var wrap = null;
        var running = 0;
        var timer = 0;
        var tries = 0;
        var view = null;
        // The pop-up on the screen, with what the game's component is given for it.
        var shown = null;
        // What the game's dialogs drew last: the id of ours, OWN for one of the game's, "" for none.
        var last = "";
        var empty = 0;
        // Those this page is through with, until the room has heard so.
        var through = {};

        function redraw() {
            if (wrap)
                wrap.redraw();
        }

        function tell(id) {
            try {
                act.popup({ id: id });
            } catch (e) {
                std.log.warn("a pop-up: the room was not told: " + ((e && e.message) || e));
            }
        }

        function done(id) {
            through[id] = true;
            tell(id);
        }

        function close(id) {
            if (gone || !shown || shown.id !== id)
                return;
            done(id);
            shown = null;
            next();
        }

        // The game keeps a component that is drawn again at the same place, with the data and the end of the one before
        // it. Like the game we draw nothing between two, so that each is a new one.
        function between() {
            last = "";
            clearTimeout(empty);
            empty = setTimeout(redraw, 0);
        }

        function draw(self) {
            var id = shown.id;
            if (shown.owner !== self) {
                var made = self.generateFanfareComponent(shown.type, [shown.about], shown.sub);
                var ours = Native.rebuild(made, Object.assign({}, made.attributes, { key: id, onClose: function () { close(id); } }), made.children);
                // One of the game's own can take the place in the same step: with a key it never goes on as ours.
                ours.key = id;
                shown = Object.assign({}, shown, { owner: self, drawn: ours });
            }
            last = id;
            return shown.drawn;
        }

        // Whether the game has the data the pop-up is drawn from. With another rating it would show a wrong number.
        function ready(p) {
            var at = KINDS[p.type](p);
            var value = data.getValue(at[0], at[1]);
            return value !== undefined && value !== null && (p.type !== RATING || value === p.rating);
        }

        function again() {
            timer = 0;
            tries += 1;
            if (tries < TRIES)
                return next();
            view.list.filter(function (p) { return !through[p.id] && !ready(p); }).forEach(function (p) { done(p.id); });
            next();
        }

        function next() {
            if (gone || !data)
                return;
            var free = view && !view.busy && data.getValue(["MainHud"], "advancing") !== true;
            if (shown && !free)
                shown = null;
            var waiting = free ? view.list.filter(function (p) { return !through[p.id]; }) : [];
            if (!shown)
                shown = waiting.filter(ready)[0] || null;
            clearTimeout(timer);
            timer = !shown && waiting.length ? setTimeout(again, AGAIN_MS) : 0;
            redraw();
        }

        function changed(now) {
            view = now;
            var there = {};
            (now ? now.list : []).forEach(function (p) {
                if (through[p.id]) {
                    there[p.id] = true;
                    tell(p.id);
                }
            });
            if (now)
                through = there;
            tries = 0;
            next();
        }

        // This game runs days itself and shows its own.
        function advancing(on) {
            if (gone || !on)
                return;
            shown = null;
            clearTimeout(timer);
            (view ? view.list : []).forEach(function (p) {
                if (!through[p.id])
                    done(p.id);
            });
            redraw();
        }

        var unwatch = store.watch(select, function (now) {
            if (!gone)
                changed(now);
        });
        native.watchScreen(function () { next(); });

        std.game.require(DATA).then(function (d) {
            if (gone || !d)
                return null;
            data = d;
            running = d.getPropertyListener(["MainHud"], "advancing", advancing);
            wrap = native.wrap(DIALOGS, "FanfareDialogsModule", {
                // The game's own come first.
                when: function (_props, self) {
                    var ours = !!shown && !self.state.fanfareCount && typeof self.generateFanfareComponent === "function";
                    if (!ours)
                        last = self.state.fanfareCount && self.state.showFanfare ? OWN : "";
                    return ours;
                },
                state: function (state, self) {
                    if (last && last !== shown.id) {
                        between();
                        return Object.assign(state, { fanfareVNode: undefined, showFanfare: false, fanfareCount: 1 });
                    }
                    return Object.assign(state, { fanfareVNode: draw(self), showFanfare: true, fanfareCount: 1 });
                }
            });
            return wrap.ready.then(function () { changed(select(store.get())); });
        }).then(null, function (e) {
            std.log.warn("the pop-ups: " + ((e && e.message) || e));
        });

        return function () {
            if (gone)
                return;
            gone = true;
            shown = null;
            clearTimeout(timer);
            clearTimeout(empty);
            if (typeof unwatch === "function")
                unwatch();
            if (data)
                data.releaseListener(running);
            native.remove();
        };
    }

    return { id: "popups", model: { select: select }, mount: mount };
});
