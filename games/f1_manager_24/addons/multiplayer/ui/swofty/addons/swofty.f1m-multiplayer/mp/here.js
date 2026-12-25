// Tells the room where this player is and, from the host's game, whether the race is paused. It draws nothing.
define(["./native", "./hub"], function (Native, Hub) {
    "use strict";

    var STEPS = [
        [/^SessionOptions$/, "options"], [/^SimulatingSessions$/, "simulating"], [/^SessionOverview/, "overview"],
        [/^(PreSession|CarSetup|Strategy|Warehouse)/, "setup"], [/^(Race|Practice|PitOptions|RaceIntro\w*|RaceCarRelease\w*|IntroView)$/, "session"],
        [/^(Post|SessionResults|Analytics|Summary|Race(Outro|Reactions|Highlights)|DriverStandings|ConstructorStandings|AdditionalCharts|DriverExp|Finances|DriverPracticeGoals|ScenarioPost)/, "results"]
    ];

    function placeIn(view, screen) {
        if (view === "RaceWeekend")
            return /^PostSession/.test(String(screen || "")) ? "results" : "weekend";
        return view === "TeamManagement" ? Hub.model.placeOf(screen) : null;
    }

    // What this player does there, for the words of the others' buttons. An older room doesn't read it.
    function stepIn(view, screen) {
        var name = String(screen || "");
        if (view === "TeamManagement")
            return /^SponsorTargetsPreRace/.test(name) ? "targets" : null;
        if (view !== "RaceWeekend")
            return null;
        var hit = STEPS.filter(function (s) { return s[0].test(name); })[0];
        return hit ? hit[1] : null;
    }

    function hosting(state) {
        var live = state && state.live;
        return !!live && (live.members || []).some(function (m) { return m.id === live.me && m.host; });
    }

    function mount(std, store, act) {
        var view = std.screen && std.screen.view;
        if (!act || typeof act.here !== "function" || ["Frontend", "TeamManagement", "RaceWeekend"].indexOf(view) < 0)
            return function () { };
        var native = Native.create(std);
        var undo = [];
        var place = placeIn(view, "");
        var step = null;
        var last = null;
        // The hub's screen is only known once the game's own navigation has answered.
        var known = view !== "TeamManagement";

        // An older launcher or room refuses the call: then nothing is asked again until something changes.
        function send() {
            if (!known)
                return;
            var session = view === "RaceWeekend" && hosting(store.get()) && std.race ? std.race.session : null;
            var paused = !!(session && session.inSession && session.paused);
            var key = place + "|" + step + "|" + paused;
            if (key === last)
                return;
            last = key;
            act.here({ place: place, paused: paused, step: step });
        }

        native.watchScreen(function (at) {
            known = true;
            place = placeIn(view, at.name);
            step = stepIn(view, at.name);
            send();
        });
        if (view === "RaceWeekend") {
            var poll = std.events.on("poll", send);
            undo.push(function () { poll.remove(); });
        }
        undo.push(store.watch(function (s) { return s && s.link && s.link.state; }, function () {
            last = null;
            send();
        }));
        send();

        return function () {
            undo.splice(0).forEach(function (f) { f(); });
            native.remove();
        };
    }

    return { id: "here", model: { placeIn: placeIn, stepIn: stepIn, hosting: hosting }, mount: mount };
});
