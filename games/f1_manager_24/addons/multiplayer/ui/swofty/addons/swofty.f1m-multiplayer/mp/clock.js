// Clock times on the game's pages. The game's script engine can leave out daylight saving, so the launcher says how many
// minutes this computer's clock is ahead of UTC. Without that word (an older launcher) the engine's own clock is used.
define([], function () {
    "use strict";

    var KEY = "utc_offset";
    var DAY_MINUTES = 24 * 60;

    function two(n) {
        return (n < 10 ? "0" : "") + n;
    }

    function isOffset(v) {
        return typeof v === "number" && isFinite(v) && Math.abs(v) <= DAY_MINUTES;
    }

    function offset(std) {
        var v = typeof std.option === "function" ? std.option(KEY, null) : null;
        return isOffset(v) ? v : null;
    }

    // `at` in milliseconds as the computer's clock shows it: { date, month (0 is January), day (one per calendar day), time }.
    function read(at, minutes) {
        var known = isOffset(minutes);
        var d = new Date(known ? at + minutes * 60000 : at);
        var date = known ? d.getUTCDate() : d.getDate();
        var month = known ? d.getUTCMonth() : d.getMonth();
        return {
            date: date, month: month,
            day: (known ? d.getUTCFullYear() : d.getFullYear()) + "-" + month + "-" + date,
            time: two(known ? d.getUTCHours() : d.getHours()) + ":" + two(known ? d.getUTCMinutes() : d.getMinutes())
        };
    }

    return { KEY: KEY, offset: offset, read: read };
});
