define(["require", "exports"], function (require, exports) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    function LapCounter(props) {
        const std = props.std;
        const h = std.h;
        const s = std.race.session;
        const leader = std.option("show_leader", true) ? std.race.leader() : null;
        return h("div", { className: "weekend-box" },
            h("div", { className: "weekend-box-session" }, s.stageName || "Race"),
            h("div", { className: "weekend-box-lap" }, "LAP " + (s.lap === null ? "-" : s.lap) + (s.totalLaps ? " / " + s.totalLaps : "")),
            leader && leader.driver ? h("div", { className: "weekend-box-leader", style: { borderLeftColor: leader.team ? leader.team.colour : undefined } }, "P1 " + leader.driver.lastName) : null);
    }

    exports.LapCounter = LapCounter;

    exports.load = function (std) {
        std.css("main.css");
        std.events.on("session:start", (e) => std.log.info(e.name + " started"));
    };
});
