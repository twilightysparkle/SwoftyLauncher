define(["./deals", "./racecontrol"], function (Deals, RC) {
    "use strict";

    var POLL_MS = 2000;
    var NOTICE_MS = 8000;
    var REDRAW_MS = 500;
    var PLUGIN = "swofty.mp";
    var RATES = [1, 2, 4, 8, 16];
    var PARTS_WAIT_S = 180;
    var client = null;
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

    function seconds(at) {
        var n = Number(at);
        if (!n)
            return Math.round(Date.now() / 1000);
        return n > 1e11 ? Math.round(n / 1000) : n;
    }

    function teamName(room, id) {
        if (id === null || id === undefined)
            return "no team yet";
        var names = room.team_names || {};
        return names[id] || "Team " + id;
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

    function names(list) {
        if (list.length <= 2)
            return list.join(" and ");
        return list.slice(0, -1).join(", ") + " and " + list[list.length - 1];
    }

    function atMenu(std) {
        return !!(std.screen && std.screen.is && std.screen.is("mainmenu"));
    }

    var SLOT = /^[A-Za-z0-9_-]{1,32}$/;
    var ICONS = {
        crown: '<path d="M3 8l4.5 4L12 5l4.5 7L21 8l-2 11H5z"/>',
        live: '<circle cx="12" cy="12" r="4" fill="{c}" stroke="none"/><circle cx="12" cy="12" r="8.5"/>',
        check: '<path d="M4.5 12.5l4.5 4.5L19.5 7"/>',
        hourglass: '<path d="M7 3h10M7 21h10M8 3c0 5 8 6 8 9s-8 4-8 9M16 3c0 5-8 6-8 9s8 4 8 9"/>',
        advance: '<path d="M4 12h14M13 6l6 6-6 6"/>',
        paused: '<rect x="6" y="5" width="4" height="14"/><rect x="14" y="5" width="4" height="14"/>',
        blocked: '<circle cx="12" cy="12" r="8.5"/><path d="M6 6l12 12"/>',
        eye: '<path d="M2 12s3.6-6.5 10-6.5S22 12 22 12s-3.6 6.5-10 6.5S2 12 2 12z"/><circle cx="12" cy="12" r="3"/>',
        plug: '<path d="M9 3v5M15 3v5M7 8h10v3a5 5 0 0 1-10 0zM12 16v5"/>',
        flag: '<path d="M5 21V4M5 4h12l-2.5 4L17 12H5"/>',
        chat: '<path d="M4 5h16v11H9l-5 4z"/>'
    };
    var TONE = { grey: "#9aa3ad", amber: "#ffc400", green: "#00c878", blue: "#3fa9f5", red: "#e10600", white: "#ffffff" };
    var NOTICE_LABEL = { deadline: "DEADLINE", host_edit: "HOST EDIT", member: "MEMBER", host: "HOST", order_refused: "REFUSED", parts: "PARTS NEEDED", stuck: "NOT PLAYING", paused: "PAUSED", info: "NOTICE", fia: "FIA", ready: "READY" };
    var NOTICE_TONE = { deadline: "amber", host_edit: "blue", member: "white", host: "red", order_refused: "red", parts: "amber", stuck: "red", paused: "amber", info: "white", fia: "red", ready: "green" };
    var NOTICE_ICON = { deadline: "hourglass", host_edit: "chat", member: "eye", host: "crown", order_refused: "blocked", parts: "flag", stuck: "plug", paused: "paused", info: "chat", fia: "flag", ready: "check" };
    var BADGE_ICON = { SPECTATING: "eye", AWAY: "plug", BLOCKED: "blocked", "GAME NOT READY": "blocked", SYNCING: "advance", READY: "check", "READY TO START": "check", WORKING: "hourglass", WAITING: "hourglass", "PARTS NEEDED": "flag" };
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
                    type: intent.career || undefined,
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
            seasons: typeof career.seasonFlow === "function",
            seasonFlow: typeof career.seasonFlow === "function" ? function () { return career.seasonFlow(); } : null,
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
            if (intent.career && !api.seasonFlow)
                return fail("create", "this Swofty Std can't make season careers; update the launcher");
            var flow = intent.career ? api.seasonFlow() : Promise.resolve({ state: "none" });
            return flow.then(function (f) {
                if (f.state === "running") {
                    trace("create: the " + intent.career + " season is being applied (" + f.stage + "), the hub reports it");
                    return "resuming";
                }
                if (f.state === "failed")
                    return fail("season", f.why);
                return born(intent, api);
            }, function (e) { return fail("season", (e && e.message) || e); });
        }

        function born(intent, api) {
            trace("newCareer team " + intent.team + (intent.career ? " season " + intent.career : ""));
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

        function finishCreate(api, intent) {
            if (!api.created)
                return fail("save", "this Swofty Std can't save a new career once it opens; update the launcher");
            trace("hub: waiting for the new career's slot");
            return within(api.created(), CREATED_WAIT_MS).then(function (r) {
                if (r.timedOut)
                    return fail("save", "the new career did not save into a slot");
                if (r.value && r.value.seasoned === false) {
                    trace("hub: saved " + r.value.slot + ", the " + r.value.career + " season is applied after the restart to the main menu");
                    return "handed";
                }
                var slot = r.value && r.value.slot ? String(r.value.slot) : null;
                trace("hub: created " + slot);
                if (intent && intent.career && (!r.value || r.value.career !== intent.career))
                    return fail("season", "the career that opened is not the " + intent.career + " season");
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
                return finishCreate(api, i);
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

    var CHAT_SHOWN = 20;
    var MOMENT_MS = 3500;
    var TEAM_LOGO_MODULE = "project/components/TeamLogo";

    function chatAgo(at, now) {
        if (!at)
            return "";
        var s = Math.max(0, Math.round((now - at) / 1000));
        if (s < 60)
            return "just now";
        if (s < 3600)
            return Math.round(s / 60) + " min ago";
        if (s < 86400)
            return Math.round(s / 3600) + " h ago";
        return Math.round(s / 86400) + " d ago";
    }

    function chatUpdate(prev, doc, away) {
        var lines = (doc && Array.isArray(doc.lines) ? doc.lines : []).slice(-CHAT_SHOWN);
        var seen = {};
        (prev.lines || []).forEach(function (l) { seen[l.id] = true; });
        var fresh = prev.lines && prev.lines.length ? lines.filter(function (l) { return !seen[l.id]; }).length : 0;
        return { lines: lines, unread: away ? (prev.unread || 0) + fresh : 0 };
    }

    var CHAT_BODY_MAX = 300;
    var CHAT_FAST_MS = 500;
    var ESCAPE_HOLD_MS = 500;
    var INPUT_FIELD = "project/components/InputField";
    var INPUT_MODULE = "common/core/Input";
    var INPUT_TYPES = "common/core/InputTypes";

    function chatPollMs(state) {
        return state.loaded && state.ready !== false ? POLL_MS : CHAT_FAST_MS;
    }

    function chatEscapeGuard(now) {
        var heldUntil = 0;
        return {
            escape: function () { heldUntil = now() + ESCAPE_HOLD_MS; },
            blocks: function (isCancel, editing) { return !!isCancel && (editing || now() < heldUntil); },
        };
    }

    function isEscape(e) {
        return !!e && (e.keyCode === 27 || e.key === "Escape" || e.key === "Esc");
    }

    function chatBody(text) {
        return String(text || "").replace(/\s+/g, " ").trim().slice(0, CHAT_BODY_MAX);
    }

    function chatSend(post, text) {
        var body = chatBody(text);
        if (!body)
            return Promise.resolve({ clear: false, error: null });
        return post("/chat", { body: body }).then(function () {
            return { clear: true, error: null };
        }, function (e) {
            return { clear: false, error: (e && e.message) || "The line was not sent." };
        });
    }

    function buildChat(std, bridge) {
        var h = std.h;
        var Component = std.preact.Component;
        var sendOn = !!(std.options && std.options.chat_send);

        class RoomChat extends Component {
            constructor(props) {
                super(props);
                this.state = { lines: [], unread: 0, error: null, sendError: null, loaded: false, ready: false, field: null, text: "", sending: false, said: null };
                this.timer = null;
                this.guard = chatEscapeGuard(Date.now);
                this.block = null;
                this.onKey = null;
                this.sendBox = null;
                this.inFlight = false;
                this.away = false;
                this.box = null;
            }
        }

        RoomChat.prototype.poll = function () {
            var self = this;
            if (self.inFlight)
                return;
            self.inFlight = true;
            var xhr = new XMLHttpRequest();
            xhr.open("GET", bridge + "/chat", true);
            xhr.timeout = 10000;
            var failed = function () {
                self.inFlight = false;
                if (self.timer !== null) {
                    self.setState({ error: "The launcher isn't answering." });
                    self.schedule();
                }
            };
            xhr.onload = function () {
                self.inFlight = false;
                var doc = null;
                try {
                    doc = JSON.parse(xhr.responseText);
                } catch (e) {
                    doc = null;
                }
                if (self.timer === null)
                    return;
                if (xhr.status !== 200 || !doc) {
                    self.setState({ error: (doc && doc.error) || "The launcher answered " + xhr.status + "." });
                    return self.schedule();
                }
                var next = chatUpdate(self.state, doc, self.away);
                next.error = doc.error || null;
                next.sendError = doc.send_error || null;
                next.loaded = true;
                next.ready = doc.ready !== false;
                self.setState(next);
                self.schedule();
            };
            xhr.onerror = failed;
            xhr.ontimeout = failed;
            xhr.send(null);
        };

        RoomChat.prototype.schedule = function () {
            var self = this;
            if (self.timer === null)
                return;
            clearTimeout(self.timer);
            self.timer = setTimeout(function () { self.poll(); }, chatPollMs(self.state));
        };

        RoomChat.prototype.editing = function () {
            var el = typeof document !== "undefined" ? document.activeElement : null;
            return !!this.focused || !!(el && this.sendBox && this.sendBox.contains && this.sendBox.contains(el));
        };

        RoomChat.prototype.leaveField = function () {
            var el = typeof document !== "undefined" ? document.activeElement : null;
            this.focused = false;
            if (el && this.sendBox && this.sendBox.contains && this.sendBox.contains(el) && typeof el.blur === "function")
                el.blur();
        };

        RoomChat.prototype.attachBox = function (el) {
            var self = this;
            if (el === self.sendBox)
                return;
            if (self.sendBox && self.sendBox.removeEventListener) {
                self.sendBox.removeEventListener("focusin", self.onFocusIn, true);
                self.sendBox.removeEventListener("focusout", self.onFocusOut, true);
            }
            self.sendBox = el;
            if (el && el.addEventListener) {
                self.onFocusIn = function () { self.focused = true; };
                self.onFocusOut = function () { self.focused = false; };
                el.addEventListener("focusin", self.onFocusIn, true);
                el.addEventListener("focusout", self.onFocusOut, true);
            }
        };

        RoomChat.prototype.guardEscape = function () {
            var self = this;
            if (!sendOn || typeof window === "undefined" || !window.addEventListener)
                return;
            self.onKey = function (e) {
                if (!isEscape(e) || !self.editing())
                    return;
                self.guard.escape();
                e.stopImmediatePropagation();
                e.preventDefault();
                self.leaveField();
            };
            window.addEventListener("keydown", self.onKey, true);
            if (!std.game || typeof std.game.require !== "function")
                return;
            Promise.all([std.game.require(INPUT_MODULE), std.game.require(INPUT_TYPES)]).then(function (ms) {
                var input = ms[0];
                var cancel = ms[1] && ms[1].InputName && ms[1].InputName.Cancel;
                if (self.timer === null || !input || !input.onShouldBlockInput || cancel === undefined)
                    return;
                self.block = function (e) { return self.guard.blocks(e && e.inputName === cancel, self.editing()); };
                input.onShouldBlockInput.add(self.block);
                self.input = input;
                self.setState({ guarded: true });
            }, function () { return null; });
        };

        RoomChat.prototype.componentDidMount = function () {
            var self = this;
            self.timer = setTimeout(function () { return null; }, 0);
            self.guardEscape();
            if (sendOn && std.game && typeof std.game.require === "function") {
                std.game.require(INPUT_FIELD).then(function (m) {
                    if (self.timer !== null && m && m.InputField)
                        self.setState({ field: m.InputField });
                }, function () { return null; });
            }
            self.poll();
        };

        RoomChat.prototype.componentWillUnmount = function () {
            clearTimeout(this.timer);
            this.timer = null;
            if (this.onKey && typeof window !== "undefined")
                window.removeEventListener("keydown", this.onKey, true);
            if (this.input && this.block)
                this.input.onShouldBlockInput.remove(this.block);
            this.attachBox(null);
        };

        RoomChat.prototype.componentDidUpdate = function () {
            if (this.box && !this.away)
                this.box.scrollTop = this.box.scrollHeight;
        };

        RoomChat.prototype.scrolled = function () {
            var box = this.box;
            if (!box)
                return;
            this.away = box.scrollTop + box.clientHeight < box.scrollHeight - 8;
            if (!this.away && this.state.unread)
                this.setState({ unread: 0 });
        };

        RoomChat.prototype.say = function (text) {
            var self = this;
            if (self.state.sending)
                return;
            self.setState({ sending: true, said: null });
            chatSend(function (path, body) { return bridgeCall(bridge, "POST", path, body); }, text).then(function (r) {
                if (self.timer === null)
                    return;
                self.setState({ sending: false, text: r.clear ? "" : self.state.text, said: r.error });
                if (r.clear) {
                    self.away = false;
                    self.poll();
                }
            });
        };

        RoomChat.prototype.latest = function () {
            this.away = false;
            if (this.box)
                this.box.scrollTop = this.box.scrollHeight;
            this.setState({ unread: 0 });
        };

        RoomChat.prototype.render = function (props, state) {
            var self = this;
            var now = Date.now();
            var rows = state.lines.map(function (l) {
                if (l.system)
                    return h("div", { key: l.id, className: "f1m-mp-chat-line f1m-mp-chat-system" }, l.body);
                return h("div", { key: l.id, className: "f1m-mp-chat-line" },
                    h("span", { className: "f1m-mp-chat-name" }, l.name || "Player"),
                    l.host ? h("span", { className: "f1m-mp-badge" }, "HOST") : null,
                    h("span", { className: "f1m-mp-chat-time" }, chatAgo(l.at, now)),
                    h("div", { className: "f1m-mp-chat-text" }, l.body));
            });
            return h("div", { className: "f1m-mp-chat" },
                h("div", { className: "f1m-mp-code-label" }, "ROOM CHAT"),
                state.error ? h("div", { className: "f1m-mp-error" }, state.error) : null,
                h("div", { className: "f1m-mp-chat-box", ref: function (el) { self.box = el; }, onScroll: function () { self.scrolled(); } },
                    rows.length ? rows : h("div", { className: "f1m-mp-note" }, state.loaded && state.ready ? "No chat yet." : "Asking the launcher...")),
                state.unread ? h("button", { className: "f1m-mp-chat-unread", onClick: function () { self.latest(); } },
                    state.unread + " new " + (state.unread === 1 ? "line" : "lines")) : null,
                state.sendError ? h("div", { className: "f1m-mp-error" }, state.sendError) : null,
                state.said ? h("div", { className: "f1m-mp-error" }, state.said) : null,
                state.field && state.guarded && sendOn ? h("div", { className: "f1m-mp-chat-send", ref: function (el) { self.attachBox(el); } },
                    h(state.field, {
                        rootClassName: "f1m-mp-chat-field",
                        text: state.text,
                        promptText: "Say something",
                        maxInputLength: CHAT_BODY_MAX,
                        commitOnCancel: false,
                        disabled: state.sending,
                        onChange: function (e) { self.setState({ text: e.text }); },
                        onCommit: function (e) { self.say(e.text); },
                    })) : h("div", { className: "f1m-mp-note" }, "Reply from the launcher."));
        };

        return RoomChat;
    }

    function Client(std) {
        var self = this;
        self.std = std;
        self.bridge = String((std.options && std.options.bridge) || "").replace(/\/+$/, "");
        self.doc = null;
        self.error = null;
        self.polling = false;
        self.busy = null;
        self.pushed = 0;
        self.continued = 0;
        self.notices = [];
        self.shown = {};
        self.picked = {};
        self.moment = null;
        self.dayDate = null;
        self.orderNote = null;
        self.teamModule = null;
        self.toastSeen = {};
        self.socket = std.native && std.native.plugin ? std.native.plugin(PLUGIN) : null;
        if (self.socket) {
            self.socket.on("state", function (doc) { self.take(doc, true); });
            self.socket.on("notice", function (n) { self.notice(n); });
            self.socket.on("topic", function (t) { self.topic(t); });
            self.socket.call("state", {}).then(function (reply) {
                if (reply && reply.status === "ok")
                    self.take(reply.result, true);
            });
            self.wireGate(std.gate);
        }
        if (std.flow && std.flow.onContinue)
            std.flow.onContinue(function () { self.continued = Date.now(); });
        if (self.bridge) {
            std.every(POLL_MS, function () { self.poll(); });
            self.poll();
        }
    }

    Client.prototype.wireGate = function (gate) {
        var self = this;
        if (!gate || !gate.onStartPressed)
            return;
        var quiet = function () { };
        var held = function (r) { self.socket.call("gate.held", { held: !!r.held }); };
        self.gate = gate;
        self.socket.on("gate.hold", function (d) { gate.hold((d && d.reason) || "multiplayer").then(held, quiet); });
        self.socket.on("gate.release", function () { gate.release().then(held, quiet); });
        self.socket.on("gate.start", function () { gate.start().catch(quiet); });
        self.socket.on("gate.drop", function () { gate.drop("the room").catch(quiet); });
        gate.onStartPressed(function (d) { self.socket.call("gate.start_pressed", d || {}); });
        gate.onPreSession(function (d) { self.socket.call("gate.pre_session", { needs: (d && d.needs) || [] }); });
    };

    Client.prototype.take = function (doc, pushed) {
        if (!doc || typeof doc !== "object")
            return;
        this.doc = doc;
        this.docAt = Date.now();
        this.error = doc.error || null;
        this.noteDay(doc.live);
        if (pushed)
            this.pushed = Date.now();
        var topics = Array.isArray(doc.topics) ? doc.topics : [];
        for (var k = 0; k < topics.length; k++)
            this.topic(topics[k]);
        var list = doc.live && Array.isArray(doc.live.notices) ? doc.live.notices : [];
        for (var i = 0; i < list.length; i++)
            this.notice(list[i]);
    };

    Client.prototype.noteDay = function (live) {
        var day = live && live.day;
        if (!day || !day.date)
            return;
        if (this.dayDate && this.dayDate !== day.date)
            this.moment = { date: day.date, at: Date.now() };
        this.dayDate = day.date;
    };

    Client.prototype.note = function (text) {
        this.orderNote = text;
        return Promise.resolve(false);
    };

    Client.prototype.myCars = function () {
        var ds = this.std.game && this.std.game.data;
        if (!ds || typeof ds.get !== "function")
            return [];
        var out = [];
        ["PlayerCar1", "PlayerCar2"].forEach(function (key) {
            var ctx = ["RaceSim", key];
            var index = ds.get(ctx, "index", null);
            if (typeof index !== "number")
                return;
            out.push({
                car: index,
                driver: String(ds.get(ctx, "driverCode", "") || ""),
                laps: ds.get(ctx, "lapsWithFuelLoad", null),
                usage: ds.get(ctx, "estimatedFuelUsagePerLap", null),
            });
        });
        return out;
    };

    Client.prototype.order = function (car, command, args) {
        var self = this;
        var native = self.std.native;
        if (!native || typeof native.call !== "function") {
            self.orderNote = "The game's native side isn't running, so the order can't be sent.";
            return Promise.resolve(false);
        }
        return native.call("race.control", "command", { car: car, command: command, args: args || {} }).then(function (r) {
            var ok = !!(r && r.status === "ok");
            self.orderNote = ok ? null : ((r && r.reason) || "The game refused the order.");
            if (ok && args && args.value !== undefined)
                self.picked[car + ":" + command] = args.value;
            return ok;
        });
    };

    Client.prototype.topic = function (t) {
        if (!t || t.id === undefined || !this.topicIds || this.topicIds[t.id])
            return;
        this.topicIds[t.id] = true;
        if (String(t.topic).indexOf("deals.") === 0)
            this.dealTopics = (this.dealTopics || []).concat([t]).slice(-50);
        if (this.rc)
            this.rc.receive(t.topic, t.body || {}, t.from || "");
    };

    Client.prototype.notice = function (n) {
        if (!n || !n.id || this.notices.some(function (x) { return x.id === n.id; }))
            return;
        TOASTS.show({ id: "notice-" + n.id, kind: NOTICE_KIND[n.kind] || "info", body: String(n.text || ""), ttl_ms: 8000 });
        this.notices.unshift({ id: n.id, kind: n.kind || "info", text: String(n.text || ""), at: seconds(n.at), seen: Date.now() });
        this.notices.sort(function (a, b) { return b.at - a.at; });
        if (this.notices.length > 20)
            this.notices.length = 20;
    };

    Client.prototype.xhr = function (method, path, body) {
        var self = this;
        return new Promise(function (resolve) {
            if (!self.bridge)
                return resolve({ error: "Start the game from the launcher while you are in a room: the launcher runs the room." });
            var xhr = new XMLHttpRequest();
            xhr.open(method, self.bridge + path, true);
            xhr.timeout = 10000;
            xhr.onload = function () {
                var doc = null;
                try {
                    doc = JSON.parse(xhr.responseText);
                } catch (e) {
                    doc = null;
                }
                if (xhr.status >= 200 && xhr.status < 300 && doc)
                    resolve({ doc: doc });
                else
                    resolve({ doc: doc, error: (doc && doc.error) || "The launcher answered " + xhr.status + "." });
            };
            xhr.onerror = function () { resolve({ error: "The launcher isn't answering. Keep it open while you play in a room." }); };
            xhr.ontimeout = xhr.onerror;
            xhr.send(method === "POST" ? JSON.stringify(body || {}) : null);
        });
    };

    Client.prototype.poll = function () {
        var self = this;
        if (self.polling)
            return;
        self.polling = true;
        self.xhr("GET", "/state").then(function (r) {
            self.polling = false;
            if (r.error && Date.now() - self.pushed < 3 * POLL_MS)
                return;
            if (r.doc)
                self.take(r.doc, false);
            self.error = r.error || (r.doc && r.doc.error) || null;
        });
    };

    Client.prototype.act = function (name, body, xhrOnly) {
        var self = this;
        if (self.busy)
            return Promise.resolve(false);
        self.busy = name;
        var viaXhr = function () {
            return self.xhr("POST", "/" + name, body).then(function (r) {
                if (r.doc)
                    self.take(r.doc, false);
                self.error = r.error || null;
                return !r.error;
            });
        };
        var std = self.std;
        var first = !xhrOnly && self.socket && std.native.available ? self.socket.call(name, body || {}).then(function (reply) {
            if (reply.status === "ok") {
                if (reply.result && reply.result.room !== undefined)
                    self.take(reply.result, true);
                self.error = null;
                return true;
            }
            if (reply.status === "unavailable")
                return viaXhr();
            self.error = reply.reason || "The room refused it.";
            return false;
        }) : viaXhr();
        return first.then(function (ok) {
            self.busy = null;
            return ok;
        }, function () {
            self.busy = null;
            return false;
        });
    };

    Client.prototype.live = function () {
        var doc = this.doc;
        return doc && doc.room && doc.live ? doc.live : null;
    };

    Client.prototype.me = function () {
        var live = this.live();
        if (!live)
            return null;
        var members = live.members || [];
        for (var i = 0; i < members.length; i++)
            if (members[i].id === live.me)
                return members[i];
        return null;
    };

    Client.prototype.waitingFor = function () {
        var live = this.live();
        if (!live || !live.day)
            return [];
        var ids = live.day.waiting_for || [];
        return (live.members || []).filter(function (m) { return ids.indexOf(m.id) >= 0; });
    };

    Client.prototype.fresh = function () {
        var now = Date.now();
        return this.notices.filter(function (n) { return now - n.seen < NOTICE_MS && now - n.at * 1000 < NOTICE_MS + POLL_MS; });
    };

    function icon(h, name, color, cls) {
        var body = ICONS[name];
        if (!body)
            return null;
        var svg = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="' + color + '" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">' + body.split("{c}").join(color) + "</svg>";
        return h("img", { className: "f1m-mp-icon" + (cls ? " " + cls : ""), src: "data:image/svg+xml," + encodeURIComponent(svg), alt: "" });
    }

    function initials(name) {
        var words = String(name || "").trim().split(/\s+/).filter(Boolean);
        if (!words.length)
            return "?";
        if (words.length === 1)
            return words[0].slice(0, 2).toUpperCase();
        return (words[0].charAt(0) + words[words.length - 1].charAt(0)).toUpperCase();
    }

    function chip(h, m, cls) {
        var style = typeof m.team === "number" ? { borderColor: "var(--team" + m.team + ")" } : null;
        return h("span", { className: "f1m-mp-pchip" + (m.connected === false ? " f1m-mp-pchip-off" : "") + (cls ? " " + cls : ""), style: style, title: m.name }, initials(m.name));
    }

    function button(h, label, onClick, opts) {
        var o = opts || {};
        return h("div", {
            className: "f1m-mp-btn" + (o.off ? " f1m-mp-btn-off" : "") + (o.light ? " f1m-mp-btn-light" : ""),
            onClick: function () { if (!o.off) onClick(); },
        }, label);
    }

    function nameOf(live, id) {
        var m = (live.members || []).filter(function (x) { return x.id === id; })[0];
        return m ? m.name : id;
    }

    function gateSeat(live, m, hostSees) {
        var gate = live.race && live.race.gate;
        var waiting = gate.waiting_for || [];
        var asking = (gate.parts || []).some(function (p) { return p.member === m.id; });
        if (asking)
            return { text: "PARTS NEEDED", badge: "f1m-mp-badge-wait" };
        if (waiting.indexOf(m.id) >= 0)
            return { text: "WAITING", badge: "f1m-mp-badge-wait" };
        if (m.id === live.me)
            return gate.ready === false ? { text: "WAITING", badge: "f1m-mp-badge-wait" } : { text: "READY TO START", badge: "f1m-mp-badge-ready" };
        if (hostSees)
            return { text: "READY TO START", badge: "f1m-mp-badge-ready" };
        return null;
    }

    var MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    var TYRES = [{ v: 2, label: "SOFT" }, { v: 1, label: "MEDIUM" }, { v: 0, label: "HARD" }, { v: 3, label: "INTER" }, { v: 4, label: "WET" }];
    var ERS = [{ v: 0, label: "NEUTRAL" }, { v: 1, label: "HARVEST" }, { v: 2, label: "BOOST" }, { v: 3, label: "TOP UP" }];
    var PACE = [{ v: 0, label: "ATTACK" }, { v: 1, label: "AGGRESSIVE" }, { v: 2, label: "STANDARD" }, { v: 3, label: "LIGHT" }, { v: 4, label: "CONSERVE" }];
    var DEFEND = [{ v: 0, label: "HOLD BEHIND" }, { v: 1, label: "NEUTRAL" }, { v: 2, label: "RACING LINE" }];
    var ATTACK = [{ v: 0, label: "HIGH RISK" }, { v: 1, label: "MEDIUM" }, { v: 2, label: "LOW RISK" }];

    function dayLabel(date) {
        var m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(String(date || ""));
        if (!m)
            return String(date || "");
        return Number(m[3]) + " " + MONTHS[Number(m[2]) - 1] + " " + m[1];
    }

    function secsLeft(c, s) {
        return Math.max(0, Math.round(s - (Date.now() - (c.docAt || Date.now())) / 1000));
    }

    function logo(h, c, m) {
        if (!c.teamModule || typeof m.team !== "number")
            return h("span", { className: "f1m-mp-logo-none" });
        return h(c.teamModule.TeamLogoSmall, { team: m.team, rootClassName: "f1m-mp-logo" });
    }

    function playerState(live, m) {
        if (m.spectator)
            return { text: "SPECTATING", badge: "f1m-mp-badge-off" };
        if (!m.connected)
            return { text: "AWAY", badge: "f1m-mp-badge-off" };
        if (m.blocked)
            return { text: "BLOCKED", badge: "f1m-mp-badge-blocked" };
        if (m.live && Array.isArray(m.live.missing) && m.live.missing.length)
            return { text: "GAME NOT READY", badge: "f1m-mp-badge-blocked" };
        if (live.day && live.day.advancing)
            return { text: "SYNCING", badge: "f1m-mp-badge-sync" };
        if (m.ready)
            return { text: "READY", badge: "f1m-mp-badge-ready" };
        return { text: "WORKING", badge: "f1m-mp-badge-wait" };
    }

    function playerRow(h, c, room, live, m) {
        var st = playerState(live, m);
        var hostSees = (live.members || []).some(function (x) { return x.id === live.me && x.host; });
        if (m.connected && !m.blocked && live.race && live.race.gate) {
            var seat = gateSeat(live, m, hostSees);
            if (seat)
                st = seat;
        }
        var row = h("div", { className: "f1m-mp-seat" + (m.id === live.me ? " f1m-mp-seat-me" : "") },
            chip(h, m, "f1m-mp-pchip-seat"),
            logo(h, c, m),
            h("span", { className: "f1m-mp-seat-name" }, m.name),
            m.host ? h("span", { className: "f1m-mp-badge f1m-mp-badge-host" }, icon(h, "crown", TONE.amber, "f1m-mp-icon-sm"), "HOST") : null,
            m.id === live.me ? h("span", { className: "f1m-mp-badge" }, "YOU") : null,
            h("span", { className: "f1m-mp-seat-team" }, teamName(room, m.team)),
            h("span", { className: "f1m-mp-badge " + st.badge }, icon(h, BADGE_ICON[st.text], "#ffffff", "f1m-mp-icon-sm"), st.text),
            m.connected && typeof m.ping_ms === "number" && m.id !== live.me ? h("span", { className: "f1m-mp-ping" }, m.ping_ms + " ms") : null);
        if (!m.blocked || typeof m.blocked !== "string")
            return row;
        return h("div", null, row, h("div", { className: "f1m-mp-blocked" }, m.blocked));
    }

    function playersPanel(h, c, room, live) {
        var day = live.day;
        return h("div", { className: "f1m-mp-players" },
            h("div", { className: "f1m-mp-panel-head" },
                h("span", { className: "f1m-mp-code-label" }, "PLAYERS"),
                day ? h("span", { className: "f1m-mp-day" }, "Day " + dayLabel(day.date)) : null),
            h("div", { className: "f1m-mp-seats" }, (live.members || []).map(function (m) { return playerRow(h, c, room, live, m); })));
    }

    function gateLeft(c, gate) {
        if (typeof gate.wait_until_ms === "number")
            return Math.max(0, Math.round((gate.wait_until_ms - Date.now()) / 1000));
        if (typeof gate.wait_s !== "number")
            return null;
        return Math.max(0, Math.round(gate.wait_s - (Date.now() - (c.docAt || Date.now())) / 1000));
    }

    function gateLine(c, live) {
        var gate = live.race && live.race.gate;
        if (!gate)
            return null;
        var host = !!(c.me() && c.me().host);
        var ids = gate.waiting_for || [];
        if (!ids.length)
            return "The session starts...";
        var asking = (gate.parts || []).map(function (p) { return p.member; });
        var timed = ids.filter(function (id) { return asking.indexOf(id) < 0; });
        var left = host && timed.length ? gateLeft(c, gate) : null;
        return (host ? "Your session start waits for " : "The host's session start waits for ") + names(ids.map(function (id) { return nameOf(live, id); })) +
            (left ? " (starting without " + names(timed.map(function (id) { return nameOf(live, id); })) + " in " + left + " s)" : "") + ".";
    }

    function partText(live, p) {
        return (p.member === live.me ? "Your" : nameOf(live, p.member) + "'s") + " pre-session screen asks for " +
            String(p.part || "a part").replace(/_/g, " ") + " on car " + p.car + " (" + p.why + ")";
    }

    function gateBlock(h, c, live) {
        var gate = live.race && live.race.gate;
        if (!gate)
            return null;
        var me = c.me();
        var host = !!(me && me.host);
        var parts = Array.isArray(gate.parts) ? gate.parts : [];
        var without = Array.isArray(gate.can_start_without) ? gate.can_start_without : [];
        var held = parts.map(function (p) { return p.member; }).filter(function (id, i, all) { return id !== live.me && all.indexOf(id) === i && without.indexOf(id) < 0; });
        var rows = [h("div", { className: "f1m-mp-gate-title" }, "SESSION START"), h("div", { className: "f1m-mp-status" }, gateLine(c, live))];
        parts.forEach(function (p) {
            rows.push(h("div", { className: "f1m-mp-notice f1m-mp-notice-parts" }, partText(live, p) + "."));
        });
        if (host && held.length)
            rows.push(h("div", { className: "f1m-mp-note" }, "A pre-session screen that asks for parts holds the start: you can start without " +
                names(held.map(function (id) { return nameOf(live, id); })) + " " + PARTS_WAIT_S / 60 + " minutes after it asked."));
        if (!host && me)
            rows.push(h("div", { className: "f1m-mp-row" }, gate.ready
                ? button(h, "NOT READY", function () { c.act("ready", { ready: false }); }, { off: !!c.busy, light: true })
                : button(h, "READY", function () { c.act("ready", { ready: true }); }, { off: !!c.busy })));
        if (host && without.length)
            rows.push(h("div", { className: "f1m-mp-row" }, button(h, "START WITHOUT " + names(without.map(function (id) { return String(nameOf(live, id)).toUpperCase(); })),
                function () { c.act("advance", { without: without }); }, { off: !!c.busy, light: true })));
        return h("div", { className: "f1m-mp-gate" }, rows);
    }

    function chip(h, label, onClick, on, off) {
        return h("span", {
            className: "f1m-mp-chip" + (on ? " f1m-mp-chip-on" : "") + (off ? " f1m-mp-chip-off" : ""),
            onClick: function () { if (!off) onClick(); },
        }, label);
    }

    function carPanel(h, c, car) {
        var off = !!c.busy;
        var ping = function (command, args) { return function () { c.order(car.car, command, args); }; };
        var picked = function (command, v) { return c.picked[car.car + ":" + command] === v; };
        var lapsNow = car.laps;
        var fuelStep = function (d) {
            var laps = Math.max(0, (typeof lapsNow === "number" ? lapsNow : 0) + d);
            var kg = typeof car.usage === "number" ? Math.round(laps * car.usage * 10) / 10 : null;
            if (kg === null)
                return c.note("Fuel needs the car's fuel usage per lap from the game.");
            c.order(car.car, "fuel_load", { fuel: kg, laps: laps });
        };
        return h("div", { className: "f1m-mp-car" },
            h("div", { className: "f1m-mp-panel-head" },
                h("span", { className: "f1m-mp-code-label" }, "CAR " + car.car + (car.driver ? " · " + car.driver : "")),
                h("span", null, null)),
            h("div", { className: "f1m-mp-row" },
                chip(h, "BOX NOW", ping("pit_call_in", { value: true }), false, off),
                chip(h, "CANCEL CALL", ping("pit_call_in", { value: false }), false, off),
                h("span", { className: "f1m-mp-chip-label" }, "TYRES"),
                TYRES.map(function (t) { return chip(h, t.label, ping("tyre_select", { value: t.v }), picked("tyre_select", t.v), off); })),
            h("div", { className: "f1m-mp-row" },
                h("span", { className: "f1m-mp-chip-label" }, "FUEL"),
                chip(h, "-1 LAP", function () { fuelStep(-1); }, false, off),
                chip(h, "+1 LAP", function () { fuelStep(1); }, false, off),
                h("span", { className: "f1m-mp-chip-label" }, "ERS"),
                ERS.map(function (e) { return chip(h, e.label, ping("ers", { value: e.v }), picked("ers", e.v), off); })),
            h("div", { className: "f1m-mp-row" },
                h("span", { className: "f1m-mp-chip-label" }, "PACE"),
                PACE.map(function (p) { return chip(h, p.label, ping("pace", { value: p.v }), picked("pace", p.v), off); })),
            h("div", { className: "f1m-mp-row" },
                h("span", { className: "f1m-mp-chip-label" }, "DEFEND"),
                DEFEND.map(function (p) { return chip(h, p.label, ping("defend", { value: p.v }), picked("defend", p.v), off); }),
                h("span", { className: "f1m-mp-chip-label" }, "ATTACK"),
                ATTACK.map(function (p) { return chip(h, p.label, ping("attack", { value: p.v }), picked("attack", p.v), off); })));
    }

    function racePanel(h, c, live) {
        var race = live.race;
        if (!race)
            return null;
        var host = !!(c.me() && c.me().host);
        var asks = Array.isArray(race.asks) ? race.asks : [];
        if (race.gate)
            return gateBlock(h, c, live);
        var status = h("div", { className: "f1m-mp-status" },
            (typeof race.session === "string" ? race.session + ": the host's game" : "The host's game") + " runs the session" +
            (typeof race.rate === "number" ? " at " + race.rate + "x" : "") + (host ? "." : ". Speed changes are asks to the host."));
        if (host)
            return h("div", { className: "f1m-mp-race" }, status, asks.map(function (a) {
                return h("div", { className: "f1m-mp-row" },
                    h("span", null, nameOf(live, a.member) + " asks for " + a.rate + "x"),
                    button(h, "SET " + a.rate + "X", function () { c.act("rate", { rate: a.rate }); }, { off: !!c.busy }));
            }));
        var cars = c.myCars();
        if (c.me() && c.me().spectator)
            return h("div", { className: "f1m-mp-race" }, status);
        return h("div", { className: "f1m-mp-race" }, status,
            h("div", { className: "f1m-mp-row" },
                RATES.map(function (r) {
                    return button(h, (race.my_ask === r ? "ASKED " : "ASK ") + r + "X", function () { c.act("rate", { rate: r }); }, { off: !!c.busy || race.rate === r, light: true });
                })),
            cars.length ? cars.map(function (car) { return carPanel(h, c, car); })
                : h("div", { className: "f1m-mp-note" }, "Your cars show here when the session has loaded."),
            c.orderNote ? h("div", { className: "f1m-mp-error" }, c.orderNote) : null);
    }

    function waitBanner(h, c, live) {
        var day = live.day;
        var me = c.me();
        if (!day || !me || day.advancing || (live.race && live.race.gate))
            return null;
        var host = !!me.host;
        if (me.spectator)
            return h("div", { className: "f1m-mp-banner" }, h("div", { className: "f1m-mp-status" },
                "You are spectating: you see the days and the race. Your team plays on the host's side."));
        var others = c.waitingFor().filter(function (m) { return m.id !== me.id; });
        var names_ = names(others.map(waitName));
        var text;
        if (!me.ready)
            text = others.length ? "Press Continue when you're done. Also waiting for " + names_ + "." : "Press Continue when you're done: everyone else is ready.";
        else
            text = others.length ? "Ready. Waiting for " + names_ + "." : "Everyone is ready: the game goes on.";
        var chips = others.map(function (m) {
            return h("span", { className: "f1m-mp-chip f1m-mp-chip-wait" }, m.name);
        });
        var buttons = [];
        buttons.push(me.ready
            ? button(h, "NOT READY", function () { c.act("ready", { ready: false }); }, { off: !!c.busy, light: true })
            : button(h, "READY", function () { c.act("ready", { ready: true }); }, { off: !!c.busy }));
        var countdown = null;
        if (host && others.length) {
            if (day.can_advance_without)
                buttons.push(button(h, "ADVANCE WITHOUT " + names(others.map(function (m) { return String(m.name || "").toUpperCase(); })),
                    function () { c.act("advance", { without: others.map(function (m) { return m.id; }) }); }, { off: !!c.busy, light: true }));
            else if (typeof day.without_after_s === "number")
                countdown = "You can go on without them in " + secsLeft(c, day.without_after_s) + " s.";
        }
        return h("div", { className: "f1m-mp-banner" + (others.length ? " f1m-mp-banner-wait" : "") },
            h("div", { className: "f1m-mp-status" }, text),
            chips.length ? h("div", { className: "f1m-mp-row" }, chips) : null,
            countdown ? h("div", { className: "f1m-mp-note" }, countdown) : null,
            h("div", { className: "f1m-mp-row" }, buttons));
    }

    function dayMoment(h, c, live) {
        var day = live.day;
        if (day && day.advancing)
            return h("div", { className: "f1m-mp-moment f1m-mp-moment-run" },
                h("div", { className: "f1m-mp-code-label" }, "ADVANCING THE DAY"),
                h("div", { className: "f1m-mp-moment-bar" }));
        if (c.moment && Date.now() - c.moment.at < MOMENT_MS)
            return h("div", { className: "f1m-mp-moment" },
                h("div", { className: "f1m-mp-code-label" }, "DAY ADVANCED"),
                h("div", { className: "f1m-mp-day" }, dayLabel(c.moment.date)),
                h("div", { className: "f1m-mp-moment-bar f1m-mp-moment-fade" }));
        return null;
    }

    function pausedText(live) {
        return "Paused: " + (live.paused.name || nameOf(live, live.paused.member)) + "'s game lacks " +
            String(live.paused.capability || "a capability") + ". The room waits for it.";
    }

    function liveBlock(h, c, room, live) {
        if (live.not_live)
            return h("div", { className: "f1m-mp-live" }, h("div", { className: "f1m-mp-status" }, notLiveLine(live)));
        var me = c.me();
        var paused = live.paused ? h("div", { className: "f1m-mp-banner f1m-mp-banner-wait" },
            h("div", { className: "f1m-mp-status" }, pausedText(live)),
            me && me.host && live.paused.member !== (me && me.id)
                ? h("div", { className: "f1m-mp-row" }, button(h, "ADVANCE WITHOUT " + String(live.paused.name || "THEM").toUpperCase(),
                    function () { c.act("advance", { without: [live.paused.member] }); }, { off: !!c.busy, light: true }))
                : null) : null;
        return h("div", { className: "f1m-mp-live" },
            live.host_left ? h("div", { className: "f1m-mp-error" }, "The host left the room. It waits for them; their game picks up where it was when they come back.") : null,
            dayMoment(h, c, live),
            paused,
            playersPanel(h, c, room, live),
            waitBanner(h, c, live),
            racePanel(h, c, live),
            notices(h, c));
    }

    function notices(h, c) {
        var notes = c.notices.slice(0, 8).map(function (n) {
            return h("div", { className: "f1m-mp-notice f1m-mp-notice-" + n.kind }, h("span", { className: "f1m-mp-when" }, ago(n.at)), icon(h, NOTICE_ICON[n.kind] || "chat", TONE[NOTICE_TONE[n.kind]] || TONE.white, "f1m-mp-icon-sm"), n.text);
        });
        return notes.length ? h("div", null, h("div", { className: "f1m-mp-code-label" }, "NOTICES"), notes) : null;
    }

    function build(std) {
        var h = std.h;
        var Component = std.preact.Component;
        var bridge = String((std.options && std.options.bridge) || "").replace(/\/+$/, "");
        var RoomChat = bridge ? buildChat(std, bridge) : null;

        class MultiplayerPage extends Component {
            componentDidMount() {
                var self = this;
                self.timer = setInterval(function () { self.forceUpdate(); }, REDRAW_MS);
            }

            componentWillUnmount() {
                clearInterval(this.timer);
            }

            shouldComponentUpdate() {
                return true;
            }

            render() {
                var c = client;
                if (!c.bridge && !c.doc)
                    return h("div", { className: "f1m-mp" },
                        h("div", { className: "f1m-mp-note" }, "Start the game from the launcher while you are in a room: the launcher runs the room."));
                var doc = c.doc;
                var room = doc && doc.room;
                if (!room)
                    return h("div", { className: "f1m-mp" },
                        c.error ? h("div", { className: "f1m-mp-error" }, c.error) : null,
                        h("div", { className: "f1m-mp-note" }, doc ? "You are in no room. Host or join one in the launcher." : "Asking the launcher..."));
                var live = c.live();
                return h("div", { className: "f1m-mp" },
                    h("div", { className: "f1m-mp-code-label" }, "ROOM CODE"),
                    h("div", { className: "f1m-mp-code" }, room.code),
                    h("div", { className: "f1m-mp-role" },
                        (room.host ? "You host this career" : "You manage " + teamName(room, room.team)) +
                        (room.version ? " · version " + room.version : "")),
                    h("div", { className: "f1m-mp-note" }, linkText(doc.link)),
                    c.error ? h("div", { className: "f1m-mp-error" }, c.error) : null,
                    live ? liveBlock(h, c, room, live) : h("div", { className: "f1m-mp-note" }, "The room's live game starts when the career is in the room."),
                    RoomChat ? h(RoomChat, {}) : null);
            }
        }

        return MultiplayerPage;
    }

    function waitName(m) {
        return m.host ? m.name + " (host: their Continue moves the day)" : m.name;
    }

    function notLiveLine(live) {
        var why = live.not_live ? " (" + live.not_live + ")" : "";
        var host = (live.members || []).some(function (m) { return m.id === live.me && m.host; });
        if (host)
            return "Your game isn't playing the room live yet" + why + ". Close the game and press Play on the room page.";
        return "Waiting for the host's game to play the room live" + why + ". Continue waits until it does.";
    }

    function stripText(c) {
        var live = c.live();
        if (!live)
            return null;
        if (live.host_left)
            return { text: "The host left: the room waits for them to come back.", kind: "host" };
        if (live.not_live)
            return { text: notLiveLine(live), kind: "host" };
        var fresh = c.fresh();
        if (fresh.length)
            return { text: fresh[0].text, kind: fresh[0].kind };
        var race = live.race;
        if (race && race.gate)
            return { text: gateLine(c, live), kind: (race.gate.parts || []).length ? "parts" : "wait" };
        var day = live.day;
        if (live.phase === 2 && day && day.advancing)
            return { text: "Advancing" + (day.next ? " to " + day.next : " the day") + "...", kind: "info" };
        var me = c.me();
        if (live.phase === 2 && day && me && (me.ready || Date.now() - c.continued < POLL_MS * 2)) {
            var waiting = c.waitingFor().filter(function (m) { return m.id !== me.id; }).map(waitName);
            if (waiting.length)
                return { text: "Ready. Waiting for " + names(waiting) + ".", kind: "wait", without: me.host && day.can_advance_without };
        }
        if (me && me.host && race && Array.isArray(race.asks) && race.asks.length)
            return { text: null, kind: "asks" };
        return null;
    }

    function towerRows() {
        if (typeof document === "undefined" || !document.querySelectorAll)
            return [];
        var out = [];
        var rows = document.querySelectorAll(".RaceStandingsRow_root");
        for (var i = 0; i < rows.length; i++) {
            var el = rows[i];
            var m = /(?:^|\s)team(\d+)(?=\s|$)/.exec(String(el.className || ""));
            var pos = el.querySelector(".RaceStandingsRow_positionLabel, .RaceStandingsRow_position");
            var name = el.querySelector(".RaceStandingsRow_name");
            out.push({ el: el, team: m ? Number(m[1]) : null, pos: pos ? String(pos.textContent || "").trim() : "", code: name ? String(name.textContent || "").trim() : "", name: name });
        }
        return out;
    }

    function tagLayer() {
        var el = document.getElementById("f1m-mp-tags");
        if (!el) {
            el = document.createElement("div");
            el.id = "f1m-mp-tags";
            el.className = "f1m-mp-tags";
            document.body.appendChild(el);
        }
        return el;
    }

    function paintTags(c) {
        var layer = tagLayer();
        layer.textContent = "";
        var live = c.live();
        if (!live)
            return;
        var byTeam = {};
        (live.members || []).forEach(function (m) {
            if (typeof m.team === "number" && !m.spectator)
                byTeam[m.team] = m;
        });
        towerRows().forEach(function (r) {
            var m = r.team !== null ? byTeam[r.team] : null;
            if (!m || !r.el.getBoundingClientRect)
                return;
            var box = (r.name || r.el).getBoundingClientRect();
            if (!box.height)
                return;
            var tag = document.createElement("div");
            tag.className = "f1m-mp-tag" + (m.connected ? "" : " f1m-mp-tag-off");
            tag.textContent = m.name;
            tag.style.left = Math.round(box.right + 6) + "px";
            tag.style.top = Math.round(box.top + (box.height - 14) / 2) + "px";
            layer.appendChild(tag);
        });
    }

    Client.prototype.tick = function () {
        var live = this.live();
        var session = live && live.race && typeof live.race.session === "string" ? live.race.session : null;
        if (session) {
            this.sessionOn = session;
            var rows = towerRows().map(function (r) { return { pos: r.pos, code: r.code, team: r.team }; });
            if (rows.length)
                this.snap = rows;
        } else if (this.sessionOn && this.snap) {
            this.recap = { session: this.sessionOn, rows: this.snap, at: Date.now(), dismissed: false };
            this.sessionOn = null;
            this.snap = null;
        }
        if (live)
            paintTags(this);
    };

    function recapCards(h, c) {
        var r = c.recap;
        var live = c.live();
        if (!r || r.dismissed || !live)
            return null;
        return (live.members || []).filter(function (m) { return !m.spectator && typeof m.team === "number"; }).map(function (m) {
            var best = r.rows.filter(function (x) { return x.team === m.team; })[0];
            return h("div", { key: "recap-" + m.id, className: "f1m-mp-recap" },
                h("div", { className: "f1m-mp-toast-kind" }, "RESULTS · " + String(r.session).toUpperCase()),
                h("div", { className: "f1m-mp-toast-title" }, m.name + " · " + teamName(c.doc.room, m.team)),
                h("div", { className: "f1m-mp-toast-text" }, best ? "Best finish P" + best.pos.replace(/^P/i, "") + " with " + best.code : "No car in the standings."),
                h("div", { className: "f1m-mp-row" }, button(h, "DISMISS", function () { r.dismissed = true; }, { light: true })));
        }).filter(Boolean);
    }

    function stripState(s, live) {
        if (live.host_left)
            return { label: "HOST LEFT", icon: "plug", tone: "red" };
        if (live.not_live)
            return { label: "NOT LIVE YET", icon: "live", tone: "grey" };
        if (s.kind === "asks")
            return { label: "HOST DECIDES", icon: "crown", tone: "blue" };
        if (s.kind === "wait")
            return { label: "WAITING FOR", icon: "hourglass", tone: "amber" };
        if (s.kind === "info" && live.day && live.day.advancing)
            return { label: "ADVANCING", icon: "advance", tone: "blue" };
        return { label: NOTICE_LABEL[s.kind] || "NOTICE", icon: NOTICE_ICON[s.kind] || "chat", tone: NOTICE_TONE[s.kind] || "white" };
    }

    function Strip(props) {
        var std = props.std;
        var h = std.h;
        var c = client;
        var live0 = c ? c.live() : null;
        if (live0 && live0.race && live0.race.gate)
            return h("div", { className: "f1m-mp-gatecard" }, gateBlock(h, c, live0));
        var s = c ? stripText(c) : null;
        var live = c ? c.live() : null;
        if (!s && live && live.phase === 2 && live.paused)
            s = { text: pausedText(live), kind: "paused" };
        if (!s && live && live.phase === 2 && c.me() && c.me().ready)
            s = { text: "Your game is set. Nothing to do until the room moves on.", kind: "ready" };
        if (!s)
            return null;
        var st = stripState(s, live);
        var me = c.me();
        var text = s.text;
        var action = null;
        if (s.kind === "asks") {
            var a = live.race.asks[0];
            var who = (live.members || []).filter(function (m) { return m.id === a.member; })[0];
            text = (who ? who.name : a.member) + " asks for " + a.rate + "x";
            action = button(h, "SET " + a.rate + "X", function () { c.act("rate", { rate: a.rate }); }, { off: !!c.busy });
        } else if (s.without) {
            var others = c.waitingFor().filter(function (m) { return !me || m.id !== me.id; });
            if (others.length)
                action = button(h, "GO ON WITHOUT THEM", function () {
                    c.act("advance", { without: others.map(function (m) { return m.id; }) });
                }, { off: !!c.busy, light: true });
        }
        var people = s.kind === "wait" ? c.waitingFor().filter(function (m) { return !me || m.id !== me.id; }) : [];
        var host = (live.members || []).filter(function (m) { return m.host; })[0];
        var day = live.day && live.day.date ? dayLabel(live.day.date) : null;
        return h("div", { className: "f1m-mp-strip f1m-mp-strip-" + s.kind + " f1m-mp-tone-" + st.tone },
            h("div", { className: "f1m-mp-strip-tab" },
                icon(h, st.icon, TONE[st.tone] || TONE.white, "f1m-mp-icon-strip"),
                h("span", { className: "f1m-mp-strip-label" }, st.label)),
            h("div", { className: "f1m-mp-strip-body" },
                people.length ? h("div", { className: "f1m-mp-strip-people" }, people.map(function (m) { return chip(h, m); })) : null,
                text ? h("div", { className: "f1m-mp-strip-text" }, text) : null),
            action,
            h("div", { className: "f1m-mp-strip-meta" },
                host ? h("span", { className: "f1m-mp-strip-hostchip" }, icon(h, "crown", TONE.amber, "f1m-mp-icon-sm"), "HOST") : null,
                day ? h("span", { className: "f1m-mp-strip-day" }, day) : null));
    }

    var KIND_LABEL = { fia: "FIA", offer: "OFFER", chat: "CHAT", info: "NOTICE", warn: "WARNING", ready: "READY" };
    var NOTICE_KIND = { deadline: "info", host_edit: "info", member: "info", host: "warn", order_refused: "warn", parts: "warn", stuck: "warn", paused: "warn" };

    function createToasts(clock) {
        var tick = typeof clock === "function" ? clock : function () { return Date.now(); };
        var items = [];
        var actionListeners = [];
        var seq = 0;
        var api = {
            show: function (opts) {
                var o = opts || {};
                var kind = Object.prototype.hasOwnProperty.call(KIND_LABEL, o.kind) ? o.kind : "info";
                var ttl = 6000;
                if (typeof o.ttl_ms === "number")
                    ttl = o.ttl_ms <= 0 ? 0 : Math.max(1000, Math.min(60000, o.ttl_ms));
                var id = o.id !== undefined && o.id !== null && String(o.id) !== "" ? String(o.id) : "toast-" + (++seq);
                var actions = Array.isArray(o.actions) ? o.actions.slice(0, 2).map(function (a) {
                    return { id: String((a && a.id) || ""), label: String((a && a.label) || "OK").toUpperCase() };
                }) : [];
                var team = typeof o.team === "number" ? o.team : null;
                var item = { id: id, kind: kind, title: String(o.title || ""), body: String(o.body || ""), team: team, at: Date.now(), ttl: ttl, actions: actions };
                items = items.filter(function (t) { return t.id !== id; });
                item.at = tick();
                items.push(item);
                if (items.length > 4)
                    items.shift();
                return id;
            },
            dismiss: function (id) {
                items = items.filter(function (t) { return t.id !== id; });
            },
            onAction: function (fn) {
                if (typeof fn !== "function")
                    return function () { };
                actionListeners.push(fn);
                return function () {
                    var i = actionListeners.indexOf(fn);
                    if (i >= 0)
                        actionListeners.splice(i, 1);
                };
            },
            act: function (id, actionId) {
                actionListeners.slice().forEach(function (fn) {
                    try { fn(id, actionId); } catch (e) { /* a listener's error stays with that listener */ }
                });
                api.dismiss(id);
            },
            list: function (now) {
                var t = typeof now === "number" ? now : tick();
                return items.filter(function (x) { return !x.ttl || t - x.at < x.ttl; });
            },
        };
        return api;
    }

    var TOASTS = createToasts();

    var OFFERS = null;

    function Offers(props) {
        var live = client ? client.live() : null;
        if (!OFFERS || !live)
            return null;
        var items = Deals.incoming((client.dealTopics || []).concat(live.topics || []), live.me);
        OFFERS.sync(items);
        var topics = (client.dealTopics || []).concat(live.topics || []);
        OFFERS.expired(topics, live.me);
        var names = {};
        (live.members || []).forEach(function (m) { names[m.id] = m.name; });
        OFFERS.progress(Deals.progress(topics, live.me, names));
        return Deals.panel(props.std.h, button, items, function (act, id) { OFFERS.answer(act, id); });
    }

    function Toasts(props) {
        var h = props.std.h;
        var c = client;
        var list = TOASTS.list();
        var recaps = c ? recapCards(h, c) : null;
        if (!list.length && !(recaps && recaps.length))
            return null;
        return h("div", { className: "f1m-mp-toasts" }, (recaps || []).concat(list.map(function (t) {
            var member = t.team !== null && c && c.teamModule ? h(c.teamModule.TeamLogoSmall, { team: t.team, rootClassName: "f1m-mp-logo" }) : null;
            return h("div", { key: t.id, className: "f1m-mp-toast f1m-mp-toast-" + t.kind + (t.team !== null ? " f1m-mp-toast-team" : ""),
                style: t.team !== null ? { borderLeftColor: "var(--team" + t.team + ")" } : null },
                h("div", { className: "f1m-mp-toast-head" },
                    member,
                    h("span", { className: "f1m-mp-toast-kind" }, KIND_LABEL[t.kind])),
                t.title ? h("div", { className: "f1m-mp-toast-title" }, t.title) : null,
                t.body ? h("div", { className: "f1m-mp-toast-text" }, t.body) : null,
                h("div", { className: "f1m-mp-row" },
                    t.actions.map(function (a) {
                        return button(h, a.label, function () { TOASTS.act(t.id, a.id); }, {});
                    }),
                    button(h, "DISMISS", function () { TOASTS.dismiss(t.id); }, { light: true })));
        })));
    }

    return {
        load: function (std) {
            std.css("main.css");
            var root = typeof globalThis !== "undefined" ? globalThis : window;
            root.swoftyMp = Object.freeze(Object.assign({}, root.swoftyMp || {}, {
                notify: Object.freeze({
                    show: TOASTS.show,
                    dismiss: TOASTS.dismiss,
                    onAction: TOASTS.onAction,
                }),
            }));
            client = new Client(std);
            OFFERS = Deals && Deals.createOffers ? Deals.createOffers({
                notify: root.swoftyMp.notify,
                send: function (m) { if (client && client.socket) client.socket.call("topic", m); },
            }) : null;
            Page = build(std);
            wire(std);
            client.topicIds = {};
            client.rc = RC.mount(std, { host: false, read: function (name, body) { return client && client.socket && std.native.available ? client.socket.call(name, body || {}) : Promise.resolve(null); }, send: function (topic, body) { return client && client.socket && std.native.available ? client.socket.call("topic", { topic: topic, body: body || {} }).then(function (reply) { return reply && reply.status === "ok" ? reply.result || null : { error: reply && reply.error ? reply.error : "the room refused it" }; }) : Promise.resolve({ error: "the room is not connected" }); } });
            if (std.game && typeof std.game.require === "function")
                std.game.require(TEAM_LOGO_MODULE).then(function (m) {
                    if (client && m && m.TeamLogoSmall)
                        client.teamModule = m;
                }, function () { return null; });
            std.ui.mount("hub.top", Strip, {}, { every: 500 });
            std.ui.mount("raceweekend.top", Strip, {}, { every: 500 });
            std.every(REDRAW_MS, function () { if (client) client.tick(); });
            std.ui.mount("hub.top", Toasts, {}, { every: 500 });
            std.ui.mount("hub.top", Offers, {}, { every: 500 });
            std.ui.mount("raceweekend.top", Offers, {}, { every: 500 });
            std.ui.mount("raceweekend.top", Toasts, {}, { every: 500 });
            std.log.info("multiplayer page ready" + (client.bridge ? "" : " (no launcher address)") +
                (std.native ? "; std.native " + std.native.state : ""));
        },
        createLaunch: createLaunch,
        createToasts: createToasts,
        noticeKind: function (kind) { return NOTICE_KIND[kind] || "info"; },
        dayLabel: dayLabel,
        playerState: playerState,
        chatUpdate: chatUpdate,
        chatAgo: chatAgo,
        chatBody: chatBody,
        chatPollMs: chatPollMs,
        chatEscapeGuard: chatEscapeGuard,
        isEscape: isEscape,
        notLiveLine: notLiveLine,
        chatSend: chatSend,
        seasonsApi: seasonsApi,
        MultiplayerPage: function (props) {
            var std = props.std;
            if (!Page)
                return std ? std.h("div", { className: "f1m-mp" }, "Loading...") : null;
            return std.h(Page, props);
        },
    };
});
