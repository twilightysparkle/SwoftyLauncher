// The last button of the game's race targets in a room: it counts who has confirmed and says who the room waits for. The
// confirm itself stays the game's own press; a second one takes it back until everyone is ready.
define(["./kit", "./native", "./words", "./days"], function (Kit, Native, Words, Days) {
    "use strict";

    var BUTTON = "project/components/ContinueButton";
    var PAGE = "project/modules/sponsorTargets/SponsorTargetsPreRaceDriver";
    var DATA = "common/core/DataStore";
    var CONFIRM = 41;
    var CHECK = "img/icons/continueCheckmark.svg";
    var ANSWER_MS = 8000;
    var SAID_MS = 6000;

    // What the button says, or null to leave the game's own. `i`: view (module days' part of the room), advance (what the
    // game's button does), pending ({ want, at, date }), said (a refusal to show), now.
    function decide(i) {
        var v = i.view;
        var me = v && Days.model.person(v, v.me);
        if (!me || i.advance !== CONFIRM || me.spectator || v.silent || v.link === "closed" || v.alone || v.racing || !v.day || v.day.advancing)
            return null;
        var into = Words.entering(v.day.entering, me, Days.model.hostOf(v), v.members);
        if (into)
            return into.open ? { label: into.label, sub: into.sub, press: "game" } : { label: into.label, sub: into.sub, press: "none" };
        var counted = Days.model.count(v, i.pending);
        if (!counted || v.notLive || v.blocked)
            return null;
        if (v.hostLeft)
            return { label: Words.forHost(Days.model.hostOf(v)), sub: "Not connected", press: "none" };
        var wait = Days.model.waits(v, i.now);
        var ready = i.pending ? i.pending.want : me.ready;
        return { label: (ready ? "Confirmed, " : "Confirm, ") + counted, press: ready ? "unready" : "game", ready: ready,
            sub: i.said || (wait ? ready || wait.left !== null ? wait.text : "To the race weekend" : ready ? "Everyone is ready" : "Everyone else is ready") };
    }

    function mount(std, store, act) {
        if (!std.screen || std.screen.view !== "TeamManagement" || !std.game || !std.game.require)
            return function () { };
        var gone = false;
        var native = Native.create(std);
        var release = Kit.use(std);
        var view = Days.model.select(store.get());
        var pending = null;
        var said = null;
        var timer = null;

        function words(advance) {
            return decide({ view: view, advance: advance, pending: pending, said: said, now: Date.now() });
        }

        function redraw() {
            button.redraw();
        }

        function later(ms, fn) {
            clearTimeout(timer);
            timer = setTimeout(function () { if (!gone) fn(); }, ms);
        }

        function say(text) {
            said = text;
            later(SAID_MS, function () { said = null; redraw(); });
            redraw();
        }

        function expect(want) {
            pending = { want: want, at: Date.now(), date: view && view.day ? view.day.date : null };
            said = null;
            later(ANSWER_MS + 50, look);
            redraw();
        }

        function look() {
            var how = Days.model.settled(pending, view, Date.now());
            if (how !== "done" && how !== "late")
                return;
            pending = null;
            if (how === "late")
                say("The room didn't answer. Press again");
        }

        function unready() {
            expect(false);
            var mine = pending;
            Promise.resolve().then(function () { return act.ready({ ready: false }); }).then(null, function () { return null; }).then(function (r) {
                if (gone || pending !== mine || (r && r.ok))
                    return;
                pending = null;
                say((r && r.reason) || "The room refused it");
            });
        }

        var presses = Native.presses(function (b) {
            var d = words(b.props && b.props.advanceType);
            return !d || d.press === "game" ? null : d.press === "unready" ? unready : function () { };
        });
        var button = native.wrap(BUTTON, "_ContinueButton", {
            when: function (props) { return !!props && !!words(props.advanceType); },
            props: function (props, self) {
                var d = words(props.advanceType);
                presses.take(self);
                props.label = Kit.model.gameText(d.label);
                props.subLabel = Kit.model.gameText(d.sub);
                if (d.press === "none")
                    props.disabled = true;
                if (d.ready)
                    props.icon = CHECK;
                props.modifiers = Kit.cls(props.modifiers, "f1m-days", d.ready && "f1m-days-ready", d.press === "none" && "f1m-days-still");
                return props;
            }
        });
        var page = null;
        native.wrap(PAGE, "SponsorTargetsPreRaceDriver", {
            inner: true,
            when: function (_props, self) { page = self; return false; }
        });

        // The room goes in and this game shows the targets again: they are confirmed for the player only when both cars still
        // have theirs. Otherwise the page is the player's.
        function goIn() {
            if (gone || !page || !page.base || typeof page.onContinue !== "function" || !Days.goes.due(view) || !Days.goes.targets(data))
                return;
            Days.goes.done(view);
            if (std.log.info)
                std.log.info("targets: into the race weekend with the room");
            page.onContinue(CONFIRM);
        }

        var data = null;
        std.game.require(DATA).then(function (m) { data = m; goIn(); }, function () { return null; });
        // The game's own confirm reaches the room through the core.
        var heard = std.flow && std.flow.onContinue ? std.flow.onContinue(function () {
            var me = view && Days.model.person(view, view.me);
            if (!gone && !pending && me && !me.spectator && !me.ready && view.day && !view.day.advancing)
                expect(true);
        }) : null;
        var unwatch = store.watch(Days.model.select, function (next) {
            if (gone)
                return;
            view = next;
            look();
            goIn();
            redraw();
        });

        return function () {
            if (gone)
                return;
            gone = true;
            clearTimeout(timer);
            unwatch();
            if (heard && heard.remove)
                heard.remove();
            presses.give();
            native.remove();
            release();
        };
    }

    return { id: "targets", model: { decide: decide }, mount: mount };
});
