// Who may stand where in the race view. The top line, the link line and the red flag's buttons share one place under the
// game's banner, its toasts and its replay prompt, and only one of the lines is there at a time: a connection in trouble,
// then what the player must hear now (a red flag, a refused order), then the link's smaller words, then the
// rest, a pause among it.
define([], function () {
    "use strict";

    var PAGE = ".DataViewContent_root, .StrategyView_root";
    var HIDDEN = ".NotificationsContainer_root.hideUI";
    var TOAST = ".Notification_root";
    var BANNER = ".mp-rc-place";
    var PAGE_LINE = ".f1m-link-page, .f1m-mp-line-page";
    // In a session the chat is a column beside the timing list, clear of every line and banner.
    var CHAT = ".mp-chat-panel-side";
    var RACE_CONTROL = ".mp-rc-panel";
    var OPENED = ".mp-chat-panel, .mp-chat-quick, " + RACE_CONTROL;

    var claims = {};
    var closers = {};

    function find(what) {
        return typeof document !== "undefined" && document.querySelector ? document.querySelector(what) : null;
    }

    // "race", "page" (the game's data or strategy page is open), "hidden" (its "hide UI" is on), or null elsewhere.
    function view(std) {
        if (!std.screen || std.screen.current !== "weekend")
            return null;
        return find(HIDDEN) ? "hidden" : find(PAGE) ? "page" : "race";
    }

    // The game draws an empty div while its banner has nothing to say.
    function bannerUp() {
        var root = find(".NotificationsContainer_root");
        var first = root && root.firstElementChild;
        return !!(first && (first.className || first.firstElementChild));
    }

    return {
        view: view,
        bannerUp: bannerUp,
        toastUp: function () { return !!find(TOAST); },
        // The banner's own place, which a line may borrow over a page.
        taken: function () { return bannerUp() || !!find(TOAST) || !!find(BANNER); },
        lineOnPage: function () { return !!find(PAGE_LINE); },
        chatOpen: function () { return !!find(CHAT); },
        raceControl: function () { return !!find(RACE_CONTROL); },
        // Something the player opened and works in: the chat, its typing row or race control.
        opened: function () { return !!find(OPENED); },
        // `what`: "trouble", "must", "note", "line", or null when `who` has nothing to say.
        claim: function (who, what) {
            if (what)
                claims[who] = what;
            else
                delete claims[who];
        },
        claimed: function (what, but) {
            return Object.keys(claims).some(function (who) { return who !== but && claims[who] === what; });
        },
        // Panels a player opens: opening one closes the others.
        panel: function (who, close) {
            closers[who] = close;
            return function () {
                if (closers[who] === close)
                    delete closers[who];
            };
        },
        opening: function (who) {
            Object.keys(closers).forEach(function (other) { if (other !== who) closers[other](); });
        }
    };
});
