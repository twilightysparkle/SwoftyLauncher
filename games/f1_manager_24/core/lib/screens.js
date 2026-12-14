// Which of the game's screens is showing, found from the DOM the stock modules render. Slots, hide rules and the
// menu entry follow it.
define(["require", "exports"], function (require, exports) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    const detectors = [
        { id: "weekend", selectors: [".RaceView_root"] },
        { id: "mainmenu", selectors: [".MainMenu_root"] },
        { id: "hub", selectors: [".TeamManagement_root", ".TeamManagementModule_root"] },
    ];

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

    exports.detect = detect;
    exports.define = define_;
    exports.detectors = () => detectors.map((d) => ({ id: d.id, selectors: d.selectors || null }));
});
