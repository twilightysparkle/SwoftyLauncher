define([], function () {
    "use strict";

    var POLL_MS = 3000;
    var Page = null;

    function ago(at) {
        if (!at)
            return "";
        var s = Math.max(0, Math.round(Date.now() / 1000 - at));
        if (s < 60)
            return "just now";
        if (s < 3600)
            return Math.round(s / 60) + " min ago";
        return Math.round(s / 3600) + " h ago";
    }

    function teamName(room, id) {
        if (id === null || id === undefined)
            return "no team yet";
        var names = room.team_names || {};
        return names[id] || "Team " + id;
    }

    function slotName(room) {
        var slot = room.slot || "";
        var parts = slot.split(/[\\/]/);
        return parts[parts.length - 1] || "its slot";
    }

    function linkText(link) {
        if (!link)
            return "";
        switch (link.state) {
            case "live": return "Connected to the room";
            case "connecting": return "Connecting to the room...";
            case "down": return "Reconnecting to the room: " + link.why;
            case "closed": return "The room is gone: " + link.why + ". Open or join it again in the launcher.";
            default: return "";
        }
    }

    function atMenu(std) {
        return !!(std.screen && std.screen.is && std.screen.is("mainmenu"));
    }


    var SLOT = /^[A-Za-z0-9_-]{1,32}$/;
    var MENU_SETTLE_MS = 1500;
    var HUB_WAIT_MS = 120000;
    var CREATED_WAIT_MS = 180000;
    var FETCH_TRIES = 5;

    function bridgeCall(bridge, method, path, body) {
        return new Promise(function (resolve, reject) {
            var xhr = new XMLHttpRequest();
            xhr.open(method, bridge + path, true);
            xhr.timeout = 10000;
            xhr.onload = function () {
                var doc = null;
                try {
                    doc = JSON.parse(xhr.responseText);
                } catch (e) {
                    doc = null;
                }
                if (xhr.status >= 200 && xhr.status < 300 && doc)
                    resolve(doc);
                else
                    reject(new Error((doc && doc.error) || "The launcher answered " + xhr.status + "."));
            };
            xhr.onerror = function () { reject(new Error("The launcher isn't answering.")); };
            xhr.ontimeout = xhr.onerror;
            xhr.send(method === "POST" ? JSON.stringify(body || {}) : null);
        });
    }

    var DIFFICULTY = ["veryEasy", "easy", "medium", "hard", "veryHard"];

    function difficulty(n) {
        var d = DIFFICULTY[Number(n)];
        return d === undefined ? undefined : d;
    }

    function seasonsApi(std) {
        var career = std.career;
        if (!career || typeof career.newCareer !== "function" || typeof career.loadGame !== "function")
            return null;
        return {
            newCareer: function (intent) {
                var s = intent.settings || {};
                var m = intent.manager || {};
                return career.newCareer({
                    team: intent.team,
                    show: false,
                    settings: {
                        firstName: m.first,
                        lastName: m.last,
                        guidance: s.first_time_guidance,
                        raceAI: difficulty(s.race_sim_ai_difficulty),
                        carDevelopment: difficulty(s.car_dev_difficulty),
                    },
                });
            },
            load: function (slot) {
                return career.loadGame(slot, { show: false });
            },
            created: typeof career.created === "function" ? function () { return career.created(); } : null,
        };
    }

    function within(promise, ms) {
        return new Promise(function (resolve, reject) {
            var timer = setTimeout(function () { resolve({ timedOut: true }); }, ms);
            Promise.resolve(promise).then(function (v) { clearTimeout(timer); resolve({ value: v }); },
                function (e) { clearTimeout(timer); reject(e); });
        });
    }

    function createLaunch(deps) {
        var started = false;
        var tries = 0;
        var busy = false;
        var resumed = false;
        var trace = deps.trace || function () {};

        function fail(step, why) {
            trace("failed at " + step + ": " + why);
            deps.log("room launch failed at " + step + ": " + why);
            return deps.post("/room/failed", { step: step, why: String(why) }).then(null, function () { return null; })
                .then(function () { return "failed"; });
        }

        function report(path, slot, step) {
            trace("report " + path + " " + slot);
            return deps.post(path, { slot: slot }).then(function () { return step; },
                function (e) { return fail("report", (e && e.message) || e); });
        }

        function load(intent, api) {
            if (!SLOT.test(String(intent.slot || "")))
                return fail("load", "the launcher named no slot");
            trace("loadGame " + intent.slot);
            return Promise.resolve().then(function () { return api.load(intent.slot); })
                .then(function () { return deps.waitHub(HUB_WAIT_MS); })
                .then(function (reached) {
                    if (!reached)
                        return deps.atMenu() ? fail("load", "the career did not open") : handed("load");
                    return report("/room/loaded", intent.slot, "loaded");
                }, function (e) {
                    return deps.atMenu() ? fail("load", (e && e.message) || e) : handed("load");
                });
        }

        function create(intent, api) {
            if (!(Number(intent.team) >= 1) || !intent.manager || !intent.manager.first || !intent.manager.last)
                return fail("create", "the launcher's new career has no team or manager");
            trace("newCareer team " + intent.team);
            return Promise.resolve().then(function () { return api.newCareer(intent); })
                .then(function (made) {
                    var slot = made && made.slot ? String(made.slot) : null;
                    trace("newCareer answered " + slot);
                    if (slot === null && !deps.atMenu())
                        return handed("create");
                    if (slot !== null && !SLOT.test(slot))
                        return fail("save", "the game reported a slot name the launcher can't use");
                    return report("/room/created", slot, "created");
                }, function (e) {
                    trace("newCareer refused: " + ((e && e.message) || e));
                    return deps.atMenu() ? fail("create", (e && e.message) || e) : handed("create");
                });
        }

        function handed(action) {
            trace(action + ": the game left the main menu, the hub finishes it");
            return "handed";
        }

        function finishCreate(api) {
            if (!api.created)
                return fail("save", "this Swofty Std can't save a new career once it opens; update the launcher");
            trace("hub: waiting for the new career's slot");
            return within(api.created(), CREATED_WAIT_MS).then(function (r) {
                if (r.timedOut)
                    return fail("save", "the new career did not save into a slot");
                var slot = r.value && r.value.slot ? String(r.value.slot) : null;
                trace("hub: created " + slot);
                if (slot === null || !SLOT.test(slot))
                    return fail("save", "the game reported no slot the launcher can use");
                return report("/room/created", slot, "created");
            }, function (e) { return fail("save", (e && e.message) || e); });
        }

        function resume() {
            if (resumed || deps.atMenu())
                return Promise.resolve("skipped");
            resumed = true;
            return deps.fetch().then(function (intent) {
                var i = intent || { action: "none" };
                trace("hub: launcher asks " + i.action);
                if (i.action === "load" && SLOT.test(String(i.slot || "")))
                    return report("/room/loaded", i.slot, "loaded");
                if (i.action !== "create")
                    return "none";
                var api = deps.api();
                if (!api)
                    return fail("api", "std.career missing at the hub");
                return finishCreate(api);
            }, function (e) {
                trace("hub: launcher not asked: " + ((e && e.message) || e));
                return "unanswered";
            });
        }

        function act(intent) {
            if (intent.action === "none")
                return Promise.resolve("none");
            var api = deps.api();
            if (!api)
                return fail("api", "std.career.newCareer or std.career.loadGame missing");
            if (intent.action === "load")
                return load(intent, api);
            if (intent.action === "create")
                return create(intent, api);
            return fail("launch", "the launcher asked for `" + intent.action + "`");
        }

        function run() {
            if (started || busy || !deps.atMenu())
                return Promise.resolve("skipped");
            busy = true;
            return deps.wait(MENU_SETTLE_MS).then(function () {
                if (!deps.atMenu())
                    return "skipped";
                return deps.fetch().then(function (intent) {
                    started = true;
                    return act(intent || { action: "none" });
                }, function (e) {
                    tries += 1;
                    if (tries >= FETCH_TRIES)
                        started = true;
                    deps.log("room launch not asked: " + ((e && e.message) || e));
                    return "unanswered";
                });
            }).then(function (r) { busy = false; return r; }, function (e) { busy = false; throw e; });
        }

        return { run: run, resume: resume, started: function () { return started; } };
    }

    function wire(std) {
        var bridge = String((std.options && std.options.bridge) || "").replace(/\/+$/, "");
        if (!bridge || !std.events)
            return null;
        var say = function (line) {
            std.log.info("room launch: " + line);
            bridgeCall(bridge, "POST", "/room/trace", { line: line }).then(null, function () { return null; });
        };
        var launch = createLaunch({
            atMenu: function () { return atMenu(std); },
            wait: function (ms) { return new Promise(function (r) { setTimeout(r, ms); }); },
            fetch: function () { return bridgeCall(bridge, "GET", "/room/launch"); },
            post: function (path, body) { return bridgeCall(bridge, "POST", path, body); },
            api: function () { return seasonsApi(std); },
            log: function (line) { std.log.info(line); },
            trace: say,
            waitHub: function (ms) {
                return new Promise(function (resolve) {
                    var sub = null;
                    var timer = setTimeout(function () { if (sub) sub.remove(); resolve(false); }, ms);
                    var seen = function (e) {
                        if (e && e.id === "hub") {
                            clearTimeout(timer);
                            if (sub) sub.remove();
                            resolve(true);
                        }
                    };
                    sub = std.events.on("screen", seen);
                    if (std.screen && std.screen.is && std.screen.is("hub"))
                        seen({ id: "hub" });
                });
            },
        });
        var again = function () { launch.run().then(null, function (e) { std.log.error("room launch: " + e); }); };
        var atHub = function () {
            launch.resume().then(function (r) { if (r !== "skipped") say("hub: " + r); },
                function (e) { std.log.error("room launch at the hub: " + e); });
        };
        var career = std.career || {};
        say("addon loaded, view " + (std.screen && std.screen.view) + ", screen " + (std.screen && std.screen.current) +
            ", newCareer " + (typeof career.newCareer) + ", created " + (typeof career.created));
        std.events.on("screen", function (e) {
            if (!e)
                return;
            say("screen " + e.id + " (view " + e.view + ")");
            if (e.id === "mainmenu")
                again();
            if (e.id === "hub")
                atHub();
        });
        again();
        if (std.screen && std.screen.is && std.screen.is("hub"))
            atHub();
        return launch;
    }

    function build(std) {
        var h = std.h;
        var Component = std.preact.Component;
        var bridge = String((std.options && std.options.bridge) || "").replace(/\/+$/, "");

        class MultiplayerPage extends Component {
            constructor(props) {
                super(props);
                this.state = { doc: null, error: null, busy: false };
                this.inFlight = false;
                this.timer = null;
            }
        }

        MultiplayerPage.prototype.request = function (method, path, body) {
            var self = this;
            if (self.inFlight || !bridge)
                return;
            self.inFlight = true;
            var xhr = new XMLHttpRequest();
            xhr.open(method, bridge + path, true);
            xhr.timeout = 10000;
            var done = function (doc, error) {
                self.inFlight = false;
                if (self.timer === null)
                    return;
                self.setState({ doc: doc || self.state.doc, error: error, busy: false });
            };
            xhr.onload = function () {
                var doc = null;
                try {
                    doc = JSON.parse(xhr.responseText);
                } catch (e) {
                    doc = null;
                }
                if (xhr.status >= 200 && xhr.status < 300 && doc)
                    done(doc, null);
                else
                    done(null, (doc && doc.error) || "The launcher answered " + xhr.status + ".");
            };
            xhr.onerror = function () { done(null, "The launcher isn't answering. Keep it open while you play in a room."); };
            xhr.ontimeout = xhr.onerror;
            xhr.send(method === "POST" ? JSON.stringify(body || {}) : null);
        };

        MultiplayerPage.prototype.componentDidMount = function () {
            var self = this;
            self.timer = setInterval(function () { self.request("GET", "/state"); }, POLL_MS);
            self.request("GET", "/state");
        };

        MultiplayerPage.prototype.componentWillUnmount = function () {
            clearInterval(this.timer);
            this.timer = null;
        };

        MultiplayerPage.prototype.sync = function () {
            if (this.inFlight)
                return;
            this.setState({ busy: true });
            this.request("POST", "/sync", { screen: std.screen ? std.screen.current : null });
        };

        MultiplayerPage.prototype.render = function (props, state) {
            var self = this;
            if (!bridge)
                return h("div", { className: "f1m-mp" },
                    h("div", { className: "f1m-mp-note" }, "Start the game from the launcher while you are in a room: the launcher runs the room."));
            var doc = state.doc;
            var room = doc && doc.room;
            if (!room)
                return h("div", { className: "f1m-mp" },
                    state.error ? h("div", { className: "f1m-mp-error" }, state.error) : null,
                    h("div", { className: "f1m-mp-note" }, doc ? "You are in no room. Host or join one in the launcher." : "Asking the launcher..."));
            var seats = (room.members || []).map(function (s) {
                return h("div", { className: "f1m-mp-seat" },
                    h("span", { className: "f1m-mp-seat-name" }, s.name),
                    s.host ? h("span", { className: "f1m-mp-badge" }, "HOST") : null,
                    h("span", { className: "f1m-mp-seat-team" }, teamName(room, s.team)),
                    s.waiting ? h("span", { className: "f1m-mp-badge f1m-mp-badge-wait" }, "CHANGES WAITING") : null);
            });
            var busy = state.busy || doc.busy;
            var menu = atMenu(std);
            var why = doc.in_game || (menu ? null :
                "Sync here from the main menu, with no career loaded. While you play, the launcher sends what you save by itself.");
            var blocked = busy || !!why;
            return h("div", { className: "f1m-mp" },
                h("div", { className: "f1m-mp-code-label" }, "ROOM CODE"),
                h("div", { className: "f1m-mp-code" }, room.code),
                h("div", { className: "f1m-mp-role" },
                    (room.host ? "You host this career" : "You manage " + teamName(room, room.team)) +
                    (room.version ? " · version " + room.version : "")),
                h("div", { className: "f1m-mp-seats" }, seats.length ? seats : h("div", { className: "f1m-mp-note" }, "No players yet.")),
                h("div", { className: "f1m-mp-status" },
                    room.status ? room.status + (room.at ? " (" + ago(room.at) + ")" : "") : "Not synced yet."),
                h("div", { className: "f1m-mp-note" }, linkText(doc.link)),
                state.error ? h("div", { className: "f1m-mp-error" }, state.error) : null,
                h("button", {
                    className: "f1m-mp-sync" + (blocked ? " f1m-mp-sync-busy" : ""),
                    disabled: blocked,
                    onClick: function () { if (!blocked) self.sync(); },
                }, busy ? "SYNCING..." : "SYNC NOW"),
                why ? h("div", { className: "f1m-mp-note" }, why) : null,
                h("div", { className: "f1m-mp-note" },
                    "Save in game before you quit: what you managed since the game's last save is lost. The launcher " +
                    "sends what you saved, and a new version from " + (room.host ? "the players" : "the host") +
                    " goes into " + slotName(room) + ": load it from Load Career. The list shows the old details " +
                    "until you restart the game."),
                h("div", { className: "f1m-mp-note" },
                    "Steam Cloud uploads " + slotName(room) + " when the game exits, and may ask about a conflict " +
                    "if another computer changed it."));
        };

        return MultiplayerPage;
    }

    return {
        load: function (std) {
            std.css("main.css");
            Page = build(std);
            wire(std);
            std.log.info("multiplayer page ready" + (std.options && std.options.bridge ? "" : " (no launcher address)"));
        },
        createLaunch: createLaunch,
        seasonsApi: seasonsApi,
        MultiplayerPage: function (props) {
            var std = props.std;
            if (!Page)
                return std ? std.h("div", { className: "f1m-mp" }, "Loading...") : null;
            return std.h(Page, props);
        },
    };
});
