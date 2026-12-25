// The room's speed at the game's own speed control. A guest's control shows the speed the race really runs at, and a press
// there only suggests one to the host. The host gets the suggestions as buttons above the same control, also while the
// race is paused, and everyone reads who changed the speed. The host's button to go on without a player whose screen holds
// the session stands in the same place.
define(["./kit", "./native", "./pause"], function (Kit, Native, Pause) {
    "use strict";

    var PANEL = "project/modules/raceWeekend/controlPanel/ControlPanel";
    var STEPPER = "project/modules/raceWeekend/controlPanel/RaceStepper";
    var EVENTS = "project/modules/raceWeekend/RaceWeekendEvents";
    var INPUT = "common/core/Input";
    var INPUT_TYPES = "common/core/InputTypes";
    var ICON = "common/components/InputIcon";
    var RATES = [1, 2, 4, 8, 16];
    // The row has the room between the two driver panels.
    var NAME_MAX = 16;
    var OFFERS = 3;
    // Presses on the way to a speed are one suggestion.
    var SETTLE_MS = 800;
    var ASK_MS = 20000;
    // The host's answer may be on its way when the host's button goes.
    var ANSWER_MS = ASK_MS + 2000;
    var SAID_MS = 6000;

    function list(v) {
        return Array.isArray(v) ? v : [];
    }

    function short(name) {
        var text = String(name || "a player");
        return text.length > NAME_MAX ? text.slice(0, NAME_MAX - 1).trim() + "…" : text;
    }

    function byId(live, id) {
        return list(live && live.members).filter(function (m) { return m.id === id; })[0] || null;
    }

    function hostOf(live) {
        return list(live && live.members).filter(function (m) { return m.host; })[0] || null;
    }

    // What this player's speed control is in the room: "host", "guest", "watch" (it only shows the speed), or null when
    // the game's own control stays as it is.
    function roleOf(state) {
        var live = state && state.live;
        var me = live && byId(live, live.me);
        if (!me || !live.race || !live.race.session || (!me.host && live.not_live))
            return null;
        if (me.host)
            return "host";
        var away = state.link && (state.link.state === "closed" || state.link.state === "down");
        return me.spectator || live.host_left || away ? "watch" : "guest";
    }

    // The suggestions the host can take now, the most wanted first: [{ rate, names, at }]. The room keeps a suggestion
    // until its speed is set, so the page leaves out old ones and those from before the host's last change.
    function offersOf(live, now) {
        var race = live.race;
        var changed = Number(race.rate_by && race.rate_by.at) || 0;
        var groups = [];
        list(race.asks).forEach(function (a) {
            var who = byId(live, a.member);
            if (!who || who.connected === false || RATES.indexOf(a.rate) < 0 || a.rate === race.rate || a.at < changed || now - a.at >= ASK_MS)
                return;
            var group = groups.filter(function (g) { return g.rate === a.rate; })[0];
            if (!group)
                groups.push(group = { rate: a.rate, names: [], at: 0 });
            group.names.push(short(who.name));
            group.at = Math.max(group.at, a.at);
        });
        return groups.sort(function (a, b) { return b.names.length - a.names.length || b.at - a.at; }).slice(0, OFFERS);
    }

    function offerText(offer) {
        var n = offer.names.length;
        return (n < 3 ? offer.names.join(" and ") : n + " players") + (n === 1 ? " suggests " : " suggest ") + offer.rate + "x";
    }

    // The speed a press on the stepper leads to, from the one it was at. The stepper only says where it would go itself.
    function step(from, shown, index) {
        var n = RATES.length;
        var up = index === (shown + 1) % n;
        var at = RATES.indexOf(from);
        return index === shown || at < 0 ? from : RATES[(at + (up ? 1 : n - 1)) % n];
    }

    function mount(std, store, act) {
        if (!std.screen || std.screen.view !== "RaceWeekend" || !act || typeof act.rate !== "function")
            return function () { };
        var release = Kit.use(std);
        var native = Native.create(std);
        var gone = false;
        var undo = [];
        var timers = {};
        var names = null;
        var icon = null;
        var held = null;
        // A guest's suggestion: being chosen, then with the host.
        var choosing = null;
        var waiting = null;
        // The last thing that happened: { text } or a change of the room's speed: { rate, before, offered, mine, instead }.
        var said = null;
        var offers = [];
        var busy = false;
        var last = null;
        var drawn = "";

        function clear(name) {
            if (timers[name])
                timers[name].remove();
            delete timers[name];
        }

        function later(name, ms, fn) {
            clear(name);
            timers[name] = std.after(ms, function () {
                delete timers[name];
                fn();
                draw();
            });
        }

        function say(what) {
            said = what;
            later("said", SAID_MS, function () { said = null; });
        }

        function state() {
            return store.get() || {};
        }

        function host() {
            return short((hostOf(state().live) || {}).name);
        }

        function send(rate, taken) {
            Promise.resolve(act.rate({ rate: rate })).then(function (r) { return r; }, function () { return null; }).then(function (r) {
                if (gone)
                    return;
                taken();
                if (!r || !r.ok) {
                    clear("answer");
                    waiting = null;
                    say({ text: String((r && r.reason) || "The room didn't take it. Try again.") });
                }
                draw();
            });
        }

        function suggest() {
            var rate = choosing;
            choosing = null;
            if (rate === null || roleOf(state()) !== "guest" || (waiting !== null && rate === waiting))
                return;
            if (rate === state().live.race.rate) {
                if (waiting === null)
                    return;
                // The room keeps one suggestion per player, and the host sees none for the speed it already has.
                clear("answer");
                waiting = null;
                return send(rate, function () { });
            }
            waiting = rate;
            said = null;
            later("answer", ANSWER_MS, function () {
                say({ text: host() + " didn't take your " + waiting + "x" });
                waiting = null;
            });
            send(rate, function () { });
        }

        function press(shown, index) {
            var live = state().live;
            if (roleOf(state()) !== "guest")
                return;
            var from = choosing !== null ? choosing : waiting !== null ? waiting : live.race.rate || RATES[shown];
            choosing = step(from, shown, index);
            later("settle", SETTLE_MS, suggest);
            draw();
        }

        function take(offer) {
            if (busy || !offer || roleOf(state()) !== "host")
                return;
            busy = true;
            send(offer.rate, function () { busy = false; });
            draw();
        }

        function goOn() {
            if (busy || !goes())
                return;
            busy = true;
            Pause.goOn().then(function (r) {
                if (gone)
                    return;
                busy = false;
                if (!r || !r.ok)
                    say({ text: String((r && r.reason) || "The room didn't take it. Try again.") });
                draw();
            });
            draw();
        }

        function goes() {
            return roleOf(state()) === "host" && Pause.late(Date.now());
        }

        function changeText() {
            var live = state().live;
            var by = live.race.rate_by;
            var asked = by && by.at !== said.before && by.asked_by;
            var mine = live.me === (hostOf(live) || {}).id;
            if (said.mine)
                return host() + " took your " + said.rate + "x";
            if (said.instead)
                return host() + " chose " + said.rate + "x, not your " + said.instead + "x";
            // The room may still hold an old suggestion of this speed. The host's page knows whether one was on offer.
            if (asked && asked !== live.me && (!mine || said.offered))
                return (mine ? "You" : host()) + " took " + short((byId(live, asked) || {}).name) + "'s " + said.rate + "x";
            // The host needs no word about a press of their own.
            return mine ? "" : host() + " set the speed to " + said.rate + "x";
        }

        function line() {
            if (choosing !== null)
                return choosing === state().live.race.rate ? "" : "Suggest " + choosing + "x to " + host();
            if (waiting !== null)
                return "Suggested " + waiting + "x to " + host() + ", waiting";
            return !said ? "" : said.text || changeText();
        }

        // The game's watch button for a replay has the same button on a controller.
        function keyFree() {
            return typeof document === "undefined" || !document.querySelector(".ReplayNotification_root.show");
        }

        // `page`: the game's data or strategy page is open and leaves room for one row. The word about the last change takes
        // the row of the last suggestion.
        function view(page) {
            var role = roleOf(state());
            var on = goes();
            var text = role && !(on && page) ? line() : "";
            var room = (page ? 1 : OFFERS) - (text ? 1 : 0) - (on ? 1 : 0);
            return {
                role: role, busy: busy, page: !!page, text: text, goOn: on,
                offers: role !== "host" ? [] : offers.slice(0, room),
                key: !!names && keyFree()
            };
        }

        function draw() {
            if (gone)
                return;
            offers = roleOf(state()) === "host" ? offersOf(state().live, Date.now()) : [];
            var next = JSON.stringify([view(), (state().live && state().live.race || {}).rate]);
            if (next === drawn)
                return;
            drawn = next;
            stepper.redraw();
            panel.redraw();
        }

        function Row(props) {
            var h = Kit.h;
            var v = props.view;
            return h("div", { className: "f1m-speed" + (v.page ? " f1m-speed-page" : "") },
                !v.text ? null : h("div", { key: "said", className: "ControlPanel_hideUIBox" },
                    h("div", { className: "ControlPanel_hideUIBoxBackground" }),
                    h("div", { className: "ControlPanel_hideUILabel" }, v.text)),
                !v.offers.length && !v.goOn ? null : h("div", { key: "offers", className: "f1m-speed-offers" }, (v.goOn ? [null] : []).concat(v.offers).map(function (offer, i) {
                    return h("div", { key: offer ? offer.rate : "go-on", className: "f1m-speed-offer" },
                        !i && v.key && icon ? h(icon, { rootClassName: "f1m-speed-key", inputName: names.Facebutton_Top }) : null,
                        h(Kit.Button, { label: offer ? offerText(offer) : "Go on without waiting", disabled: v.busy, onSelect: function () { if (offer) take(offer); else goOn(); } }));
                })));
        }

        var panel = native.wrap(PANEL, "ControlPanel", {
            inner: true,
            render: function (vnode, at) {
                // The panel itself knows: only the race view has the row for hiding the game's screens.
                var v = view(at.props.showHideUIToggle === false);
                if (at.props.hideUI || /\bhidden\b/.test(at.props.modifiers || "") || (!v.offers.length && !v.text && !v.goOn))
                    return undefined;
                return Native.append(vnode, at.h(Row, { key: "f1m-speed", view: v }));
            }
        });

        var stepper = native.wrap(STEPPER, "GameSpeedStepper", {
            when: function () { var role = roleOf(state()); return role === "guest" || role === "watch"; },
            props: function (props) {
                var at = RATES.indexOf(state().live.race.rate);
                var shown = at < 0 ? props.listIndex : at;
                return Object.assign(props, {
                    listIndex: shown, disabled: props.disabled || roleOf(state()) !== "guest",
                    onChange: function (index) { press(shown, index); }
                });
            }
        });

        function isPress(e) {
            return !e.button || typeof e.button.isPressed !== "function" || e.button.isPressed();
        }

        function onInput(e) {
            if (!e || !names)
                return false;
            if (e.inputName === held && !isPress(e)) {
                held = null;
                return true;
            }
            // Only what is on screen can be taken: no button while the game shows another screen or hides its own.
            if (e.inputName !== names.Facebutton_Top || !isPress(e) || (!offers.length && !goes()) || busy || !keyFree() || native.dialogOpen()
                || !document.querySelector(".f1m-speed-offer"))
                return false;
            held = e.inputName;
            if (goes())
                goOn();
            else
                take(offers[0]);
            return true;
        }

        function look() {
            var live = state().live;
            var role = roleOf(state());
            var race = role && live.race;
            var now = race ? { session: JSON.stringify(race.session), rate: race.rate, at: race.rate_by ? race.rate_by.at : null } : null;
            if (!now || !last || now.session !== last.session) {
                ["settle", "answer", "said"].forEach(clear);
                choosing = waiting = said = null;
            } else if (role !== "guest") {
                ["settle", "answer"].forEach(clear);
                choosing = waiting = null;
            }
            if (now && last && now.session === last.session && last.rate && now.rate && now.rate !== last.rate) {
                clear("answer");
                say({ rate: now.rate, before: last.at, offered: offers.some(function (o) { return o.rate === now.rate; }), mine: waiting === now.rate, instead: waiting !== null && waiting !== now.rate ? waiting : null });
                waiting = null;
            }
            last = now;
            draw();
        }

        // The game itself asks for 1x when a player leaves the map camera at high speed. A guest's game would send that to
        // the host as a suggestion nobody made.
        std.game.require(EVENTS).then(function (events) {
            if (gone || !events || typeof events.SetPlaybackRate !== "function")
                return;
            var stock = events.SetPlaybackRate;
            var ours = function () {
                var role = gone ? null : roleOf(state());
                return role === "guest" || role === "watch" ? undefined : stock.apply(this, arguments);
            };
            events.SetPlaybackRate = ours;
            undo.push(function () { if (events.SetPlaybackRate === ours) events.SetPlaybackRate = stock; });
        }, function () { return null; });

        Promise.all([INPUT, INPUT_TYPES, ICON].map(function (id) {
            return std.game.require(id).then(null, function () { return null; });
        })).then(function (m) {
            var signal = m[0] && m[0].onShouldBlockInput;
            if (gone || !signal || !m[1] || !m[1].InputName)
                return;
            names = m[1].InputName;
            icon = (m[2] && m[2].ControllerExclusiveInputIcon) || null;
            signal.add(onInput);
            undo.push(function () { signal.remove(onInput); });
            draw();
        }).then(null, function (e) { std.log.warn("speed: no controller button: " + ((e && e.message) || e)); });

        undo.push(store.watch(function (s) {
            var race = s && s.live && s.live.race;
            return JSON.stringify([roleOf(s), race && [race.session, race.rate, race.rate_by, race.asks], list(s && s.live && s.live.members).map(function (m) { return [m.id, m.name, m.connected]; })]);
        }, look, { now: true }));
        // A suggestion runs out without a word from the room, a replay button comes and goes, and a screen is open for long.
        var tick = std.every(500, function () { if (offers.length || roleOf(state()) === "host") draw(); });
        undo.push(function () { tick.remove(); });

        return function () {
            gone = true;
            Object.keys(timers).forEach(clear);
            undo.splice(0).forEach(function (f) { f(); });
            native.remove();
            release();
        };
    }

    return { id: "speed", model: { roleOf: roleOf, offersOf: offersOf, offerText: offerText, step: step }, mount: mount };
});
