define(["require", "exports"], function (require, exports) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    const CORNERS = ["top-right", "top-left", "bottom-left", "bottom-right"];
    const CORNER_LABELS = { "top-right": "Top right", "top-left": "Top left", "bottom-left": "Bottom left", "bottom-right": "Bottom right" };
    const FLAG_TEXT = {
        "yellow": "Yellow flag",
        "safety-car": "Safety car",
        "safety-car-ending": "Safety car in this lap",
        "vsc": "Virtual safety car",
        "vsc-ending": "VSC ending",
        "red": "Red flag",
        "chequered": "Chequered flag",
    };
    const SESSIONS = {
        "practice": "Practice",
        "qualifying": "Qualifying",
        "sprint-qualifying": "Sprint Qualifying",
        "sprint": "Sprint",
        "race": "Race",
    };
    const BANNER_MS = 6000;
    const stats = { laps: 0, lastFlag: "none" };
    let banner = null;

    function lapTime(seconds) {
        if (typeof seconds !== "number")
            return "-";
        const ms = Math.floor(seconds * 1000 + 1e-6);
        const m = Math.floor(ms / 60000);
        const s = Math.floor(ms / 1000) % 60;
        return m + ":" + (s < 10 ? "0" : "") + s + "." + ("00" + (ms % 1000)).slice(-3);
    }

    function lapLabel(session) {
        if (session.lap === null)
            return "-";
        return session.totalLaps ? session.lap + " / " + session.totalLaps : String(session.lap);
    }

    function WeekendBox(props) {
        const std = props.std;
        const h = std.h;
        const s = std.race.session;
        const flag = std.option("show_flag", true) !== false ? FLAG_TEXT[s.flag.name] : null;
        return h("div", { className: "hello-weekend hello-weekend-" + cornerOf(std) },
            h("div", { className: "hello-weekend-title" }, "HELLO WEEKEND"),
            h("div", { className: "hello-weekend-row" },
                h("span", null, SESSIONS[s.kind] || s.stageName || "Race weekend"),
                h("span", { className: "hello-weekend-value" }, "Lap " + lapLabel(s))),
            flag ? h("div", { className: "hello-weekend-flag hello-weekend-flag-" + s.flag.name }, flag) : null);
    }

    function FastestLapBanner(props) {
        const std = props.std;
        const h = std.h;
        if (!banner || Date.now() > banner.until)
            return null;
        const driver = std.race.driver(banner.driverId);
        const team = driver ? std.race.team(driver.teamId) : null;
        return h("div", { className: "hello-fastest", style: { borderLeftColor: team ? team.colour : undefined } },
            h("div", { className: "hello-fastest-title" }, "FASTEST LAP"),
            h("div", { className: "hello-fastest-row" },
                h("span", { className: "hello-fastest-driver" }, driverName(driver)),
                h("span", { className: "hello-fastest-time" }, lapTime(banner.time))));
    }

    function driverName(driver) {
        return driver ? (driver.lastName || driver.code || "") : "";
    }

    function HelloPage(props) {
        const std = props.std;
        const h = std.h;
        const leader = std.race.leader();
        return h("div", { className: "hello-weekend-page" },
            h("div", { className: "hello-weekend-page-title" }, "Hello from " + std.addon.name + " " + std.addon.version),
            h("div", null, "Box: " + CORNER_LABELS[cornerOf(std)] + ", flag " + (std.option("show_flag", true) !== false ? "shown" : "hidden") + "."),
            h("div", null, stats.laps + " laps completed by all cars since the view loaded; last flag " + stats.lastFlag + "."),
            leader && leader.driver ? h("div", null, "Leading: " + leader.driver.fullName) : null);
    }

    exports.WeekendBox = WeekendBox;
    exports.FastestLapBanner = FastestLapBanner;
    exports.HelloPage = HelloPage;

    function cornerOf(std) {
        return CORNERS.indexOf(std.option("corner")) >= 0 ? std.option("corner") : "top-right";
    }

    exports.load = function (std) {
        let corner = cornerOf(std);
        std.css("main.css");
        let box = std.ui.mount("weekend." + corner, WeekendBox);
        std.events.on("option", (e) => {
            if (e.addon !== std.addon.id || e.key !== "corner" || cornerOf(std) === corner)
                return;
            corner = cornerOf(std);
            box.remove();
            box = std.ui.mount("weekend." + corner, WeekendBox);
        });
        std.events.on("lap", () => { stats.laps++; });
        std.events.on("flag", (e) => {
            if (FLAG_TEXT[e.name])
                stats.lastFlag = FLAG_TEXT[e.name].toLowerCase();
            std.log.info("flag " + e.previous + " -> " + e.name);
        });
        std.events.on("fastest-lap", (e) => {
            banner = { driverId: e.driverId, time: e.time, until: Date.now() + BANNER_MS };
            std.log.info("fastest lap " + driverName(std.race.driver(e.driverId)) + " " + lapTime(e.time));
        });
        std.events.on("session:start", (e) => {
            banner = null;
            std.log.info("session " + e.name + " (" + e.kind + ") started");
        });
        std.log.info("loaded in " + std.screen.view + ", box in weekend." + corner);
    };
});
