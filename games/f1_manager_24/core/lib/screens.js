// Which of the game's screens is showing, found from the DOM the stock modules render. Slots, hide rules and the
// menu entry follow it.
define(["require", "exports", "./trigger"], function (require, exports, trigger) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    const detectors = [
        { id: "weekend", selectors: [".RaceView_root"] },
        { id: "mainmenu", selectors: [".MainMenu_root"] },
        { id: "hub", selectors: [".TeamManagement_root", ".TeamManagementModule_root"] },
    ];

    // What the game's three navigations send its C++ after each step, which the DOM's few names don't show.
    const NAVIGATIONS = ["FrontendScreenChanged", "ManagementScreenChanged", "RaceViewChanged"];

    function present(selector) {
        try {
            const element = document.querySelector(selector);
            return !!element && !element.classList.contains("hidden");
        }
        catch (e) {
            return false;
        }
    }

    function detect() {
        for (const detector of detectors) {
            if (detector.test) {
                try {
                    if (detector.test())
                        return detector.id;
                }
                catch (e) { }
                continue;
            }
            if (detector.selectors.some(present))
                return detector.id;
        }
        return "other";
    }

    function define_(id, test) {
        const existing = detectors.findIndex((d) => d.id === id);
        const detector = typeof test === "function" ? { id, test } : { id, selectors: [].concat(test) };
        if (existing >= 0)
            detectors[existing] = detector;
        else
            detectors.unshift(detector);
    }

    // The weekend's screens between two sessions, by their names in the game's navigation.
    const BETWEEN = {
        PreSession: { id: "preparation", root: ".PreSessionView_root" },
        SessionOverview: { id: "overview", root: ".SessionOverview_root" },
    };

    // What the native side hears of the screen `id`. The weekend's overview and set-up screen have no name among the
    // detectors: one is up once the game's navigation is at it (`weekend`) and its view is drawn, with no options menu and
    // no transition over it.
    function nativeId(id, weekend) {
        const named = id || "other";
        const between = named === "other" && weekend ? BETWEEN[weekend] : null;
        return between && present(".RaceWeekend_root") && present(between.root) && !present(".RaceWeekend_transition")
            ? between.id : named;
    }

    // The management screens that only show the career, so that a new day may come in under them. On any other the player may
    // be in the middle of something: a contract, a design, a sponsor, a vote, the team's looks, a new season.
    const SHOWING = ["Dashboard", "Calendar", "Inbox", "Headquarters", "Cars", "CarPartsDevelopment", "CarWarehouse",
        "CarsCurrentProjects", "Drivers", "DriverDetails", "Staff", "StaffDetails", "PitCrew", "Engineering", "Finances",
        "FinancesObligations", "FinancesCostCap", "Board", "MyProfile", "Standings", "StandingsGrandPrix", "CircuitList",
        "CircuitListCircuitInfo", "Scouting"];

    // Whether a new day may come in: the hub is on `management`, one of those, with no dialog over it.
    function free(id, management) {
        return id === "hub" && SHOWING.indexOf(management) >= 0 && !document.querySelector(".Layer_background.darken");
    }

    // say() tells the screen `read` gives now; check() only when that isn't what was told last, since a view is drawn
    // after the step that leads to it.
    function teller(read, tell) {
        let told = null;
        function say() {
            told = read();
            tell(told);
        }
        return { say, check() { if (read() !== told) say(); } };
    }

    exports.nativeId = nativeId;
    exports.free = free;
    exports.teller = teller;
    exports.onNavigate = (fn) => trigger.watch((args) => {
        if (NAVIGATIONS.indexOf(args[0]) >= 0)
            fn();
    }, "the player's way through the screens");
    exports.detect = detect;
    exports.define = define_;
    exports.detectors = () => detectors.map((d) => ({ id: d.id, selectors: d.selectors || null }));
});
