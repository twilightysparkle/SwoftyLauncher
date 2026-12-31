define(["./racecontrol", "require", "./mp/index", "./mp/place", "./mp/words"], function (RC, load, Frame, Place, Words) {
    "use strict";

    var POLL_MS = 2000;
    var REDRAW_MS = 500;
    var XHR_LIMIT_MS = 15000;
    // The room itself asks the player 15 s after its word.
    var AGAIN_KEPT_MS = 10000;
    var PLUGIN = "swofty.mp";
    var client = null;
    var UI = null;
    var LAUNCH = null;

    function covered(place) {
        return !!UI && UI.covers(place);
    }

    // For what the room may know but nobody waits for. An older launcher refuses these calls.
    function tell(name, body) {
        if (!client || !client.socket || !client.std.native.available)
            return Promise.resolve({ ok: false, reason: null });
        return Promise.resolve(client.socket.call(name, body || {})).then(function (r) {
            return { ok: !!r && r.status === "ok", reason: (r && r.reason) || null };
        }, function (e) { return { ok: false, reason: (e && e.message) || null }; });
    }

    var STORE = null;

    // The player's own option and the room's list, so a screen can be turned off for everyone without a new launcher.
    function screensOff(std, doc) {
        return (std.option ? std.option("ui_off", "") : "") + " " + String((doc && doc.ui_off) || "");
    }

    // What the core shares between the games by itself. The same lists turn one off on this PC, or for everyone.
    var SHARED = ["knowledge", "messages", "laps", "replays"];

    // The core forgets what is off with the connection that said so.
    function shareSwitch(std, words) {
        var told = {};
        var native = std.native || {};
        function sync() {
            if (!native.available)
                return;
            var off = String(words() || "").split(/[\s,]+/);
            SHARED.forEach(function (name) {
                var out = off.indexOf(name) >= 0;
                if (out === !!told[name])
                    return;
                told[name] = out;
                Promise.resolve(native.call("race.puppet", name, { on: !out })).then(function (r) {
                    // A core that keeps it off itself answers unavailable.
                    if (!r || (r.status !== "ok" && r.status !== "unavailable"))
                        std.log.warn("could not turn the room's " + name + (out ? " off" : " on") + ": " + ((r && r.reason) || "no answer"));
                }, function (e) { std.log.warn("could not switch the room's " + name + ": " + ((e && e.message) || e)); });
            });
        }
        if (native.on)
            native.on("connection", function (c) {
                told = {};
                if (c && c.available)
                    sync();
            });
        sync();
        return sync;
    }

    function startUi(std) {
        if (typeof load !== "function" || !Frame)
            return;
        var warn = function (line) { std.log.error(line); };
        load(["./mp/store"], function (Store) {
            try {
                var store = STORE = Store.create(client, { log: warn });
                UI = Frame.create({
                    std: std,
                    store: store,
                    act: Object.assign({}, store.act, {
                        here: function (a) { return tell("here", a); },
                        choice: function (a) { return tell("choice", a); },
                        together: function (a) { return tell("together", a); },
                        result: function (a) { return tell("result", a); },
                        pause: function (a) { return tell("pause", a); },
                        seasonSeen: function (a) { return tell("season_seen", a); },
                        strip: function (a) { return tell("strip", a); },
                        popup: function (a) { return tell("popup", a); },
                        again: function (part) { return client.takeAgain(part); },
                        notAgain: function (a) { return client.notAgain(a); },
                        trace: function (line) {
                            std.log.info(line);
                            if (TRACE)
                                TRACE(line);
                        }
                    }, LAUNCH ? { openCareer: function (a) { return LAUNCH.open(a && a.slot); } } : {}),
                    log: warn,
                    load: function (id, ok, failed) { load([id], ok, failed); },
                    off: function () { return screensOff(std, client && client.doc); },
                });
                store.watch(function (s) { return !!(s && s.room); }, function (room) { UI.sync(room); }, { now: true });
                var share = shareSwitch(std, function () { return screensOff(std, client && client.doc); });
                store.watch(function (s) { return (s && s.ui_off) || ""; }, function () { UI.sync(); share(); });
                std.events.on("option", function () { UI.sync(); share(); });
            } catch (e) {
                warn("the room's screens are off: " + ((e && e.stack) || e));
            }
        }, function (e) { warn("the room's screens are off, mp/store did not load: " + ((e && e.message) || e)); });
    }

    function seconds(at) {
        var n = Number(at);
        if (!n)
            return Math.round(Date.now() / 1000);
        return n > 1e11 ? Math.round(n / 1000) : n;
    }

    var CALM_EVERY_MS = 1000;
    var CALM_FOR_MS = 300000;
    var SAVING_LAYER = 2;
    var TUTORIAL_LAYER = 9;
    var LAST_DIALOG_LAYER = 11;

    // Whether anything of the game lies over its page: a menu, a dialog or a tutorial's page. A page whose layers can't
    // be read counts as covered. The line the game shows while it saves counts too.
    function underDialog(doc) {
        var box = doc && doc.getElementsByClassName("LayerCollection")[0];
        if (!box)
            return true;
        return Array.prototype.some.call(box.children || [], function (layer) {
            var said = layer.getAttribute("layerPriority");
            var p = Number(said);
            if (said === null || said === "" || !isFinite(p))
                return layer.children.length > 0;
            if (p === TUTORIAL_LAYER)
                return ["TutorialComms_root", "HelpScreen_root"].some(function (name) { return layer.getElementsByClassName(name).length > 0; });
            return p <= LAST_DIALOG_LAYER;
        });
    }

    // After the game made the room's career: tells the launcher each second whether the career's home is open with
    // nothing over it, for as long as the launcher wants to know.
    function sayCalm(deps) {
        var since = deps.now();
        var over = false;
        var every = deps.every(CALM_EVERY_MS, look);
        function end() {
            if (over)
                return;
            over = true;
            every.remove();
        }
        function look() {
            if (over)
                return;
            if (deps.now() - since > CALM_FOR_MS)
                return end();
            deps.post("/room/calm", { calm: !!deps.calm() }).then(function (r) { if (!r || r.more !== true) end(); }, end);
        }
        look();
    }

    function atMenu(std) {
        return !!(std.screen && std.screen.is && std.screen.is("mainmenu"));
    }

    // The main menu's page has no career in it. The career's home can still be drawn there, empty, by whatever loads the
    // game's own page for it, so there it says nothing about the career.
    function atCareer(std, id) {
        return id === "hub" && !!std.screen && std.screen.view !== "Frontend";
    }

    // Whether the game is at work with its saves, null where it doesn't say.
    function savesBusy(std) {
        try {
            var said = std.game.data.get(["Save"], "isBusy", null);
            return typeof said === "boolean" ? said : null;
        } catch (e) {
            return null;
        }
    }

    var SLOT = /^[A-Za-z0-9_-]{1,32}$/;
    var MENU_SETTLE_MS = 1500;
    var HUB_WAIT_MS = 120000;
    var CREATED_WAIT_MS = 180000;
    var FETCH_TRIES = 5;
    var ASK_AGAIN_MS = [3000, 6000, 12000, 24000];
    var PREPARE_MS = 30000;
    var SILENT_MS = 30000;
    // The game throws a load away without a word while it is at work with its saves, as it is from its start until it has
    // read them all. The room's load waits for that to be over, and one that was lost all the same is sent again.
    var SAVE_LOOK_MS = 100;
    var FREE_LOOKS = 5;
    var BUSY_MS = 120000;
    var STALL_MS = 1000;
    var SENDS = 3;
    var AGAIN_SWITCH = "load_again";
    var NO_MENU_MS = 60000;
    var ENGINE = "common/core/Engine";
    var OPENS_CAREER = ["LoadGame", "ContinueGame", "NewCareer", "StartScenario"];
    var KEPT_LINES = 30;
    var STILL_BUSY = "The game is still busy with its saves. Wait a moment, then try again.";
    var NOT_READY = "The game didn't get ready to open the save. Try again, or close the game and press Play on the room page.";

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
            load: function (slot, wanted) {
                return career.loadGame(slot, { show: false, wanted: wanted });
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

    var LOST = {};

    function createLaunch(deps) {
        var started = false;
        var tries = 0;
        var busy = false;
        var resumed = false;
        var unsent = false;
        var trace = deps.trace || function () {};
        var after = deps.after || function () {};
        // Whether something opened a career on this page already, and whether that can be told at all.
        var opened = deps.opened || function () { return false; };
        var watched = deps.watched || function () { return true; };
        var info = { state: "pending", action: null, slot: null, step: null, why: null };

        function now(state, more) {
            info = Object.assign({}, info, { state: state, step: null, why: null }, more || {});
            if (deps.changed)
                deps.changed(info);
        }

        function fail(step, why) {
            now("failed", { step: step, why: String(why) });
            trace("failed at " + step + ": " + why);
            deps.log("room launch failed at " + step + ": " + why);
            return deps.post("/room/failed", { step: step, why: String(why) }).then(null, function () { return null; })
                .then(function () { return "failed"; });
        }

        function report(path, slot, step) {
            trace("report " + path + " " + slot);
            return deps.post(path, { slot: slot }).then(function () { now(step, { slot: slot || info.slot }); return step; },
                function (e) { return fail("report", (e && e.message) || e); });
        }

        function load(intent, api) {
            if (!SLOT.test(String(intent.slot || "")))
                return fail("load", "the launcher named no slot");
            unsent = false;
            if (!deps.saveBusy || switchedOff())
                return send(intent, api, 1, false);
            return whenFree(intent, api, 1, deps.clock());
        }

        function switchedOff() {
            return !!deps.offs && deps.offs(AGAIN_SWITCH);
        }

        // Sends the load once the game is done with its saves. `from` is when the wait for that began.
        function whenFree(intent, api, nth, from) {
            var before = deps.opens();
            var free = 0;
            var said = false;
            function look() {
                if (!deps.atMenu()) {
                    trace("load: the main menu was left before " + intent.slot + " was sent");
                    started = false;
                    now("none");
                    return Promise.resolve("skipped");
                }
                if (deps.opens() !== before) {
                    now("none");
                    trace("load: something opened a career first, " + intent.slot + " is left to the button");
                    return Promise.resolve("left");
                }
                var busyNow = deps.saveBusy();
                if (busyNow === null) {
                    trace("load: this game doesn't say whether it is busy with its saves, " + intent.slot + " is sent once");
                    return send(intent, api, nth, false);
                }
                var waited = Math.round((deps.clock() - from) / 1000);
                free = busyNow ? 0 : free + 1;
                if (busyNow && !said) {
                    said = true;
                    trace("save handler busy, waiting");
                }
                if (free >= FREE_LOOKS) {
                    if (said)
                        trace("save handler free after " + waited + " s");
                    return send(intent, api, nth, true, from);
                }
                if (deps.clock() - from >= BUSY_MS) {
                    trace("save handler still busy after " + waited + " s, " + intent.slot + " is not sent");
                    return fail("load", STILL_BUSY);
                }
                return deps.wait(SAVE_LOOK_MS).then(look);
            }
            return look();
        }

        // Whether the game surely took no load since it was sent: it never was at work with a save, still shows its main
        // menu, nobody opened anything, and this page never stood still, so nothing went by unseen. Any doubt is a no.
        function wasLost(began, over) {
            var before = deps.opens();
            var from = deps.clock();
            var last = from;
            function look() {
                var at = deps.clock();
                if (over() || began() || deps.saveBusy() !== false || at - last > STALL_MS || !deps.atMenu() || deps.opens() !== before || switchedOff())
                    return Promise.resolve(false);
                last = at;
                if (at - from > SILENT_MS)
                    return Promise.resolve(true);
                return deps.wait(SAVE_LOOK_MS).then(look);
            }
            return look();
        }

        function send(intent, api, nth, guarded, from) {
            trace("loadGame " + intent.slot + (nth > 1 ? " (" + nth + ")" : ""));
            var wanted = true;
            var waits = false;
            var began = false;
            var held = false;
            var heard = guarded ? deps.onSaveBusy(function () { began = true; }) : null;
            // Asked for the last time right before the load goes out.
            function goes() {
                began = false;
                if (wanted && guarded && deps.saveBusy() !== false) {
                    held = true;
                    wanted = false;
                }
                return wanted;
            }
            function done() {
                if (heard)
                    heard.remove();
                heard = null;
            }
            return within(Promise.resolve().then(function () { return api.load(intent.slot, goes); }), deps.prepareMs || PREPARE_MS)
                .then(function (r) {
                    if (r.timedOut) {
                        // A load that gets ready after this is not sent any more: the player may have pressed again.
                        wanted = false;
                        return null;
                    }
                    waits = true;
                    after(SILENT_MS, function () {
                        if (waits && deps.atMenu())
                            trace("load: " + intent.slot + " was sent, and the game is still at its main menu after " + SILENT_MS / 1000 + " s");
                    });
                    trace("load sent (" + nth + ")");
                    var hub = deps.waitHub(HUB_WAIT_MS);
                    if (!heard || nth >= SENDS || !watched())
                        return hub;
                    return Promise.race([hub, wasLost(function () { return began; }, function () { return !waits; }).then(function (lost) { return lost ? LOST : hub; })]);
                })
                .then(function (reached) {
                    waits = false;
                    done();
                    if (reached === LOST) {
                        trace("load (" + nth + ") was lost: the game never began it");
                        return whenFree(intent, api, nth + 1, deps.clock());
                    }
                    if (reached === null)
                        return deps.atMenu() ? fail("prepare", NOT_READY) : handed("load");
                    if (!reached)
                        return deps.atMenu() ? fail("load", "the career did not open") : handed("load");
                    return report("/room/loaded", intent.slot, "loaded");
                }, function (e) {
                    done();
                    // The game never got this load: whatever career opens next isn't the room's.
                    unsent = !!(e && e.notSent);
                    if (held && !unsent)
                        return whenFree(intent, api, nth, from);
                    return unsent || deps.atMenu() ? fail("load", (e && e.message) || e) : handed("load");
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
                    if (f.ended)
                        f.ended.then(function (end) { return end && end.state === "failed" ? fail("season", end.why) : null; });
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
            }, function (e) { return fail((e && e.step) || "save", (e && e.message) || e); });
        }

        function resume() {
            if (resumed || deps.atMenu())
                return Promise.resolve("skipped");
            resumed = true;
            return deps.fetch().then(function (intent) {
                var i = intent || { action: "none" };
                trace("hub: launcher asks " + i.action);
                if (i.action === "load" && unsent)
                    return "none";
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

        // The menu's button. It never runs beside the start the launcher asks for, and only ever loads a save.
        function open(slot) {
            var name = String(slot || info.slot || "");
            if (busy)
                return Promise.resolve({ ok: false, reason: "The career is opening already." });
            if (!deps.atMenu())
                return Promise.resolve({ ok: false, reason: "Go back to the main menu first." });
            if (!SLOT.test(name))
                return Promise.resolve({ ok: false, reason: "The launcher named no save. Close the game and press Play on the room page." });
            busy = true;
            started = true;
            return Promise.resolve().then(function () { return act({ action: "load", slot: name }); }).then(function (r) {
                busy = false;
                if (r === "skipped" || r === "left")
                    return { ok: false, reason: r === "left" ? "Another career is opening." : "Go back to the main menu first." };
                return r === "failed" ? { ok: false, reason: info.why } : { ok: true, reason: null };
            }, function (e) {
                busy = false;
                return { ok: false, reason: String((e && e.message) || e) };
            });
        }

        function act(intent) {
            if (intent.action === "none") {
                now("none", { action: null });
                return Promise.resolve("none");
            }
            now("opening", { action: intent.action, slot: SLOT.test(String(intent.slot || "")) ? intent.slot : null });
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
                    if (intent && intent.action === "load") {
                        if (!deps.atMenu())
                            return "skipped";
                        if (opened()) {
                            // The game may still stay at this menu, so the room's button has to be free.
                            started = true;
                            now("none");
                            trace("load: something opened a career first, " + intent.slot + " is left to the button");
                            return "left";
                        }
                    }
                    started = true;
                    return act(intent || { action: "none" });
                }, function (e) {
                    tries += 1;
                    trace("launcher not asked, try " + tries + " of " + FETCH_TRIES + ": " + ((e && e.message) || e));
                    if (tries >= FETCH_TRIES)
                        started = true;
                    else if (watched())
                        after(ASK_AGAIN_MS[tries - 1], function () {
                            if (!started && !opened())
                                (deps.again || run)();
                        });
                    now("none");
                    deps.log("room launch not asked: " + ((e && e.message) || e));
                    return "unanswered";
                });
            }).then(function (r) { busy = false; return r; }, function (e) { busy = false; throw e; });
        }

        return { run: run, resume: resume, open: open, info: function () { return info; }, started: function () { return started; } };
    }

    // A line for the launcher's trace, once the room launch is wired; only the page's own log until then.
    var TRACE = null;

    function wire(std) {
        var bridge = String((std.options && std.options.bridge) || "").replace(/\/+$/, "");
        if (!bridge || !std.events)
            return null;
        // What the launcher didn't hear is told with the next line it does hear.
        var kept = [];
        var tell = function (line, of) {
            bridgeCall(bridge, "POST", "/room/trace", { line: line }).then(function () {
                kept.splice(0).forEach(function (k) {
                    tell("late, " + Math.round((Date.now() - k.at) / 1000) + " s ago: " + k.line, k);
                });
            }, function () {
                kept.push(of);
                if (kept.length > KEPT_LINES)
                    kept.shift();
            });
        };
        TRACE = function (line) { tell(line, { at: Date.now(), line: line }); };
        // These lines name save slots, so they stay out of native.log, which takes no debug lines.
        var keep = function (line) { (std.log.debug || std.log.info)(line); };
        var say = function (line) {
            keep("room launch: " + line);
            TRACE(line);
        };
        var opens = 0;
        var watching = false;
        if (std.game && typeof std.game.require === "function")
            std.game.require(ENGINE).then(function (engine) {
                if (!engine || typeof engine.sendEvent !== "function")
                    return;
                var send = engine.sendEvent;
                engine.sendEvent = function (name) {
                    if (OPENS_CAREER.indexOf(name) >= 0)
                        opens += 1;
                    return send.apply(this, arguments);
                };
                watching = true;
            }, function () { return null; });
        var launch = createLaunch({
            atMenu: function () { return atMenu(std); },
            wait: function (ms) { return new Promise(function (r) { setTimeout(r, ms); }); },
            fetch: function () { return bridgeCall(bridge, "GET", "/room/launch"); },
            post: function (path, body) { return bridgeCall(bridge, "POST", path, body); },
            api: function () { return seasonsApi(std); },
            log: keep,
            trace: say,
            after: function (ms, f) { setTimeout(f, ms); },
            opened: function () { return opens > 0; },
            opens: function () { return opens; },
            clock: function () { return Date.now(); },
            saveBusy: function () { return savesBusy(std); },
            onSaveBusy: function (f) {
                try {
                    return std.game.data.watch(["Save"], "isBusy", function (on) { if (on) f(); }, { immediate: false });
                } catch (e) {
                    return null;
                }
            },
            offs: function (name) { return screensOff(std, client && client.doc).split(/[\s,]+/).indexOf(name) >= 0; },
            watched: function () { return watching; },
            again: function () { again(); },
            changed: function (info) {
                if (client)
                    client.launch = info;
                if (STORE)
                    STORE.refresh();
            },
            waitHub: function (ms) {
                return new Promise(function (resolve) {
                    var sub = null;
                    var timer = setTimeout(function () { if (sub) sub.remove(); resolve(false); }, ms);
                    var seen = function (e) {
                        if (e && atCareer(std, e.id)) {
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
        var again = function () { launch.run().then(made).then(null, function (e) { std.log.error("room launch: " + e); }); };
        var atHub = function () {
            launch.resume().then(made).then(function (r) { if (r !== "skipped") say("hub: " + r); },
                function (e) { std.log.error("room launch at the hub: " + e); });
        };
        var calmSaid = false;
        var made = function (r) {
            if (r !== "created" || calmSaid)
                return r;
            calmSaid = true;
            sayCalm({
                now: function () { return Date.now(); },
                every: function (ms, f) { return std.every(ms, f); },
                post: function (path, body) { return bridgeCall(bridge, "POST", path, body); },
                calm: function () {
                    return !!(std.screen && std.screen.is && std.screen.is("hub")) && atCareer(std, "hub") &&
                        !(std.menu && std.menu.isOpen) && !underDialog(document);
                },
            });
            return r;
        };
        var career = std.career || {};
        say("addon loaded, view " + (std.screen && std.screen.view) + ", screen " + (std.screen && std.screen.current) +
            ", newCareer " + (typeof career.newCareer) + ", created " + (typeof career.created));
        var menuSeen = atMenu(std);
        if (!menuSeen && std.screen && std.screen.view === "Frontend")
            setTimeout(function () {
                if (!menuSeen && std.screen.view === "Frontend")
                    say("no main menu after " + NO_MENU_MS / 1000 + " s, the game shows " + (std.screen.current || "nothing known"));
            }, NO_MENU_MS);
        std.events.on("screen", function (e) {
            if (!e)
                return;
            say("screen " + e.id + " (view " + e.view + (e.weekend ? ", at " + e.weekend : "") + ")");
            if (e.id === "mainmenu") {
                menuSeen = true;
                again();
            }
            if (atCareer(std, e.id))
                atHub();
        });
        again();
        if (std.screen && std.screen.is && std.screen.is("hub") && atCareer(std, "hub"))
            atHub();
        return launch;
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
        self.moment = null;
        self.goneAt = 0;
        self.dayDate = null;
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
        var warn = function (what, e) {
            if (self.std.log && self.std.log.warn)
                self.std.log.warn("room: " + what + ": " + ((e && e.message) || e));
        };
        var held = function (r) { self.socket.call("gate.held", { held: !!r.held }); };
        self.gate = gate;
        self.socket.on("gate.hold", function (d) { gate.hold((d && d.reason) || "multiplayer").then(held, quiet); });
        self.socket.on("gate.release", function () { gate.release().then(held, quiet); });
        self.socket.on("gate.start", function () { gate.start().catch(function (e) { warn("the session start did not go through", e); }); });
        self.socket.on("gate.drop", function () {
            self.forgetAgain();
            gate.drop("the room").catch(quiet);
        });
        self.socket.on("gate.again", function (d) { self.askAgain(d); });
        if (gate.onAlone)
            gate.onAlone(function () { self.goneAt = Date.now(); });
        gate.onStartPressed(function (d) {
            clearTimeout(self.againTimer);
            self.againAsked = null;
            self.socket.call("gate.start_pressed", Object.assign({}, d, self.again ? self.again.seen() : null));
        });
        gate.onPreSession(function (d) { self.socket.call("gate.pre_session", { needs: (d && d.needs) || [] }); });
    };

    // Module again presses a start once more that a load took away. On a page that has just loaded the room's word can come
    // before that module is there, so it is kept for it. Without the module the room hears so and asks the player.
    Client.prototype.askAgain = function (asked) {
        this.logAgain(this.again ? "asked, the page is ready for it" : "asked before the page was ready for it");
        if (this.again)
            return this.again.ask(asked);
        var self = this;
        if (this.againAsked) {
            this.againAsked.asked = asked;
            return;
        }
        this.againAsked = { at: Date.now(), asked: asked };
        this.againTimer = setTimeout(function () {
            self.againAsked = null;
            self.logAgain("the page never got ready for it");
            self.notAgain({ why: "unread" });
        }, AGAIN_KEPT_MS);
    };

    Client.prototype.takeAgain = function (part) {
        var self = this;
        var kept = this.againAsked;
        this.again = part;
        clearTimeout(this.againTimer);
        this.againAsked = null;
        if (kept) {
            this.logAgain("the page is ready for it " + (Date.now() - kept.at) + " ms after it was asked");
            part.ask(kept.asked);
        }
        return function () {
            if (self.again === part)
                self.again = null;
        };
    };

    Client.prototype.forgetAgain = function () {
        clearTimeout(this.againTimer);
        this.againAsked = null;
        if (this.again)
            this.again.drop();
    };

    Client.prototype.logAgain = function (text) {
        if (this.std.log && this.std.log.info)
            this.std.log.info("again: " + text);
    };

    Client.prototype.notAgain = function (body) {
        return this.socket ? this.socket.call("gate.not_again", body) : Promise.resolve(null);
    };

    // The module says nothing to the gate when the room ends for this player, so a held session start is let go here.
    Client.prototype.leaveGate = function (doc) {
        var gone = (doc.room !== undefined && !doc.room) || (!!doc.link && doc.link.state === "closed");
        if (gone)
            this.forgetAgain();
        if (!gone || !this.gate || !this.gate.held)
            return;
        this.gate.release().then(null, function () { });
        this.goneAt = Date.now();
    };

    var SESSIONS = {
        1: "Practice 1", 2: "Practice 2", 4: "Practice 3", 5: "Qualifying 1", 6: "Qualifying 2", 7: "Qualifying 3", 9: "Race",
        12: "Sprint", 14: "Sprint Qualifying 1", 15: "Sprint Qualifying 2", 16: "Sprint Qualifying 3"
    };

    // The room says a session as the game does: a running one as the state of the host's game, an open start as its page's
    // press. Every page here reads its name.
    function named(session) {
        if (!session || typeof session !== "object")
            return session;
        return SESSIONS[session.weekend_stage] || SESSIONS[session.session_type] || SESSIONS[session.stage] || "The session";
    }

    function nameSessions(race) {
        if (!race)
            return;
        race.session = named(race.session);
        if (race.gate)
            race.gate.session = named(race.gate.session);
    }

    Client.prototype.take = function (doc, pushed) {
        if (!doc || typeof doc !== "object")
            return;
        nameSessions(doc.live && doc.live.race);
        this.leaveGate(doc);
        this.doc = doc;
        this.docAt = Date.now();
        this.error = doc.error || null;
        this.noteDay(doc.live);
        if (pushed)
            this.pushed = Date.now();
        var topics = (Array.isArray(doc.topics) ? doc.topics : []).concat((doc.live && doc.live.topics) || []);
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

    Client.prototype.topic = function (t) {
        if (!t || t.id === undefined || !this.topicIds || this.topicIds[t.id])
            return;
        this.topicIds[t.id] = true;
        if (this.rc)
            this.rc.receive(t.topic, t.body || {}, t.from || "");
    };

    Client.prototype.notice = function (n) {
        if (!n || !n.id || this.notices.some(function (x) { return x.id === n.id; }))
            return;
        this.notices.unshift({ id: n.id, kind: n.kind || "info", text: String(n.text || ""), at: seconds(n.at) });
        this.notices.sort(function (a, b) { return b.at - a.at; });
        if (this.notices.length > 20)
            this.notices.length = 20;
    };

    Client.prototype.xhr = function (method, path, body) {
        var self = this;
        return new Promise(function (resolve) {
            if (!self.bridge)
                return resolve({ error: "Start the game from the launcher while you are in a room: the launcher runs the room." });
            // Every request ends, whatever becomes of it: one that never does would be waited for until the view closes.
            // The core stops a request that takes too long, and the page only hears of that as an abort.
            var limit = setTimeout(function () { gone(); }, XHR_LIMIT_MS);
            var finish = function (answer) {
                clearTimeout(limit);
                resolve(answer);
            };
            var gone = function () { finish({ error: "The launcher isn't answering. Keep it open while you play in a room." }); };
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
                    finish({ doc: doc });
                else
                    finish({ doc: doc, error: (doc && doc.error) || "The launcher answered " + xhr.status + "." });
            };
            xhr.onerror = xhr.ontimeout = xhr.onabort = gone;
            try {
                xhr.send(method === "POST" ? JSON.stringify(body || {}) : null);
            } catch (e) {
                gone();
            }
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

    function nameOf(live, id) {
        var m = (live.members || []).filter(function (x) { return x.id === id; })[0];
        return m ? m.name : id;
    }

    function pausedText(live) {
        return "Paused: " + (live.paused.name || nameOf(live, live.paused.member)) + "'s game lacks " +
            String(live.paused.capability || "a capability") + ". The room waits for it.";
    }

    function notLiveLine(live) {
        var why = live.not_live ? " (" + live.not_live + ")" : "";
        var host = (live.members || []).some(function (m) { return m.id === live.me && m.host; });
        if (host)
            return "Your game isn't playing the room live yet" + why + ". Close the game and press Play on the room page.";
        return "Waiting for the host's game to play the room live" + why + ". Continue waits until it does.";
    }

    function inTrouble(live) {
        return !!live && !!(live.host_left || live.not_live || live.paused);
    }

    // The link line explains these, or the waiting band while it is up. Only without both does the strip do it.
    function troubleTold() {
        var waiting = UI ? UI.part("waiting") : null;
        return covered("strip.link") || !!(waiting && waiting.band && waiting.band.up);
    }

    function troubleText(live) {
        if (live.host_left)
            return { text: "The host left: the room waits for them to come back.", kind: "host" };
        if (live.not_live)
            return { text: notLiveLine(live), kind: "host" };
        return { text: pausedText(live), kind: "paused" };
    }

    var ALONE = "The room is gone. You can go on alone.";
    var ALONE_MS = 15000;

    function aloneText(c, now) {
        return c && c.goneAt && now - c.goneAt < ALONE_MS ? ALONE : null;
    }

    var NAME_FITS = 20;

    // Players choose their names, and the line at the top of the race has one row for them.
    function shortName(name) {
        var letters = Array.from(String(name));
        return letters.length > NAME_FITS ? letters.slice(0, NAME_FITS - 3).join("").trim() + "..." : letters.join("");
    }

    function shortNames(live, text) {
        return ((live && live.members) || []).reduce(function (said, m) {
            var name = String(m.name || "");
            // The room starts its sentences with a capital, also when a name comes first.
            return name ? [name, name.charAt(0).toUpperCase() + name.slice(1)].reduce(function (t, n) { return t.split(n).join(shortName(n)); }, said) : said;
        }, String(text));
    }

    // Whose game the race waits for before its lights. The host's own panel says it while it is up.
    function loadingText(live) {
        var panel = UI ? UI.part("startwait") : null;
        var loading = panel && panel.isUp() ? null : Words.stillLoading(live);
        return loading && loading.text;
    }

    // Who has the running session paused. The host's game also stands still for its menus or for itself, which is no
    // press of the player and only told to the others.
    // What holds the session, as the room names it: for the others, and for the player it stands for.
    var STANDS = {
        setup: ["is changing the set-up", "while you change the set-up"],
        strategy: ["is changing the strategy", "while you change the strategy"],
        question: ["is answering the team", "while you answer the team"],
        radio: ["is reading a radio message", null],
        menu: ["has a menu open", "while this menu is open"],
        overlay: ["has the Steam overlay open", null],
        replay: ["is watching a replay", null]
    };

    function pausedBy(live) {
        var race = live && live.race;
        if (!race || !(race.session || race.at_lights === true) || !(race.paused || race.stand))
            return null;
        var pressed = !!(race.pause && race.pause.on);
        var by = race.stand ? race.stand.by : race.paused.by;
        var why = race.stand ? race.stand.why : (pressed && race.pause.why) || "";
        if (why === "red_flag")
            return "The session is stopped by a red flag";
        if (why === "loading" && Words)
            return loadingText(live);
        var text = STANDS[why];
        if (by === live.me) {
            if (text)
                return text[1] ? "The session stands " + text[1] : null;
            return pressed ? "You paused the session" : null;
        }
        var name = shortName((race.stand && race.stand.who) || (pressed && race.pause.who) || nameOf(live, by) || "The host");
        // One that every player sees, not only the player who watches it.
        if (why === "replay" && race.replay)
            return name + " is showing a replay";
        if (text)
            return name + " " + text[0];
        if (why === "pause" || (pressed && !race.stand))
            return name + " paused the session";
        return name + (race.stand ? "'s game is standing still" : "'s game is paused");
    }

    // The seconds of the host's race also stop coming when its game stands still, while the connection is fine.
    function staleText(live) {
        var host = (live.members || []).filter(function (m) { return m.host; })[0];
        var link = client && client.doc && client.doc.link;
        if (host && host.connected !== false && typeof host.ping_ms === "number" && !live.host_left && (!link || link.state === "live"))
            return shortName(host.name || "The host") + "'s game is standing still";
        return "Nothing has come from the host's race for 5 seconds. The connection may have dropped.";
    }

    // A guest's race stands for as long as the host's does, so the way out stands beside the reason all that time.
    var WAY_OUT = "Leave the room in the launcher to go on alone.";

    function withWayOut(live, text) {
        var me = (live.members || []).filter(function (m) { return m.id === live.me; })[0];
        var by = live.race.stand ? live.race.stand.by : live.race.paused ? live.race.paused.by : null;
        return !me || me.host || (by === live.me && live.race.frames_stale !== true) ? text : text.replace(/\.$/, "") + ". " + WAY_OUT;
    }

    // This guest's own race stands at its lights: nothing of the host's has come yet.
    var AT_LIGHTS = "Waiting for the host's race to start. " + WAY_OUT;

    function saysWayOut(text) {
        return !!text && text.slice(-WAY_OUT.length) === WAY_OUT;
    }

    var RACE_NOTICE_S = 8;
    var RACE_NOTICES = ["order_refused", "stuck", "race"];
    // The line itself says it while it is so.
    var PAUSE_NOTICE = /(paused the session|game is paused)\.?$/;

    function freshNotices(notices, now) {
        return (notices || []).filter(function (n) { return RACE_NOTICES.indexOf(n.kind) >= 0 && n.text && Math.abs(now / 1000 - n.at) < RACE_NOTICE_S; });
    }

    function raceProblem(live, notices, now) {
        if (!live || !live.race || !live.race.session)
            return null;
        var problem = freshNotices(notices, now).filter(function (n) { return n.kind === "order_refused" || (n.kind === "stuck" && live.race.frames_stale !== true); })[0];
        return problem ? problem.text : null;
    }

    // What a player must hear during a session and no screen says.
    function raceText(live, notices, now, note, red) {
        // A guest's race stands before its lights until the host's is there, and the room names no session before that.
        if (live && live.race && !live.race.session && live.race.at_lights !== true && live.race.scene && live.race.scene.step === "waiting" && !live.host_left)
            return "Waiting for " + shortName(nameOf(live, (live.members.filter(function (m) { return m.host; })[0] || {}).id) || "the host");
        if (!live || !live.race || (!live.race.session && live.race.at_lights !== true))
            return null;
        var stale = live.race.frames_stale === true;
        var fresh = freshNotices(notices, now);
        var problem = raceProblem(live, notices, now);
        if (problem)
            return problem;
        if (red)
            return shortNames(live, red);
        if (note)
            return shortNames(live, note);
        var paused = pausedBy(live);
        if (paused)
            return withWayOut(live, paused);
        if (stale)
            return withWayOut(live, staleText(live));
        if (live.race.at_lights === true)
            return AT_LIGHTS;
        var said = fresh.filter(function (n) { return n.kind === "race" && !PAUSE_NOTICE.test(n.text); })[0];
        return said ? shortNames(live, said.text) : null;
    }

    var BETWEEN = /^(SessionOptions|SessionOverview|PreSession)/;

    function lineText(live, notices, now, note, red, between) {
        if (inTrouble(live) && !troubleTold())
            return troubleText(live).text;
        // Between two sessions the game's own screens say what comes next.
        return between ? null : raceText(live, notices, now, note, red);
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
    };

    // Nothing of the room lies over the game, except this one line while its own screen can't say it.
    function Strip(props) {
        var live = client ? client.live() : null;
        var now = Date.now();
        var pause = UI ? UI.part("pause") : null;
        var red = UI ? UI.part("redflag") : null;
        var at = props.std.screen || {};
        var between = at.view === "RaceWeekend" && BETWEEN.test(String(at.weekend || ""));
        // A refused order stands in the driver's own panel while module orders is there.
        var heard = client && UI && UI.part("orders") && !(client.me() && client.me().host) ? (client.notices || []).filter(function (n) { return n.kind !== "order_refused"; }) : client && client.notices;
        var flag = red && red.text(false);
        var line = aloneText(client, now) || lineText(live, heard, now, pause && pause.note(now), flag, between);
        var kind = !line ? null : aloneText(client, now) || (inTrouble(live) && !troubleTold()) ? "trouble"
            : line === raceProblem(live, heard, now) ? "problem" : flag && line === shortNames(live, flag) ? "flag" : saysWayOut(line) ? "stands" : "line";
        var where = Place ? Place.view(props.std) : null;
        if (Place)
            Place.claim("strip", at.view !== "RaceWeekend" ? null : kind === "trouble" ? "trouble" : kind === "flag" || kind === "problem" ? "must" : kind === "stands" ? "line" : kind);
        if (!stripMay(kind, where, !!(client && client.me() && client.me().host)))
            return null;
        var place = at.weekend === "SessionOptions" ? " f1m-mp-line-under" : where === "page" ? " f1m-mp-line-page" : where ? " f1m-mp-line-low" : "";
        return props.std.h("div", { className: "f1m-mp-line" + place }, line);
    }

    // One line at a time. With the game's screens hidden only a lost connection, a guest's red flag and a guest's race that
    // stands are worth one, and over a page of the game not the flag either, in the banner's place while that is free.
    function stripMay(kind, where, host) {
        if (!kind || !Place)
            return !!kind;
        if (Place.claimed("trouble", "strip") || ((kind === "line" || kind === "stands") && Place.claimed("note", "strip")))
            return false;
        if (where === "page")
            return (kind === "trouble" || kind === "stands") && !Place.taken();
        return where !== "hidden" || kind === "trouble" || kind === "stands" || (kind === "flag" && !host);
    }

    // What the host must know beside the red flag's dialog, which has the middle of the screen.
    function Beside(props) {
        var red = UI ? UI.part("redflag") : null;
        var text = red && !(Place && Place.chatOpen()) ? red.text(true) : null;
        return text ? props.std.h("div", { className: "f1m-mp-beside" }, shortNames(client && client.live(), text)) : null;
    }

    return {
        load: function (std) {
            std.css("main.css");
            var root = typeof globalThis !== "undefined" ? globalThis : window;
            root.swoftyMp = Object.freeze(Object.assign({}, root.swoftyMp || {}, {
                notify: Object.freeze({
                    show: function (o) {
                        var inbox = o && covered("notices") ? UI.part("inbox") : null;
                        if (inbox && inbox.notify)
                            return inbox.notify.show(o);
                        var news = o && UI ? UI.part("news") : null;
                        return news && news.show(o) && o.id !== undefined ? String(o.id) : null;
                    },
                    dismiss: function (id) {
                        var inbox = UI ? UI.part("inbox") : null;
                        if (inbox && inbox.notify)
                            inbox.notify.dismiss(id);
                    },
                    onAction: function (fn) {
                        var inbox = UI ? UI.part("inbox") : null;
                        return inbox && inbox.notify ? inbox.notify.onAction(fn) : function () { };
                    },
                }),
            }));
            client = new Client(std);
            LAUNCH = wire(std);
            client.topicIds = {};
            client.rc = RC.mount(std, { host: false, quiet: true, read: function (name, body) { return client && client.socket && std.native.available ? client.socket.call(name, body || {}) : Promise.resolve(null); }, send: function (topic, body) { return client && client.socket && std.native.available ? client.socket.call("topic", { topic: topic, body: body || {} }).then(function (reply) { return reply && reply.status === "ok" ? reply.result || null : { error: reply && reply.error ? reply.error : "the room refused it" }; }) : Promise.resolve({ error: "the room is not connected" }); } });
            std.ui.mount("hub.top", Strip, {}, { every: 500 });
            std.ui.mount("raceweekend.top", Strip, {}, { every: 250 });
            std.ui.mount("raceweekend.right", Beside, {}, { every: 500 });
            std.every(REDRAW_MS, function () { if (client) client.tick(); });
            startUi(std);
            std.log.info("multiplayer ready" + (client.bridge ? "" : " (no launcher address)") +
                (std.native ? "; std.native " + std.native.state : ""));
        },
        createLaunch: createLaunch,
        sayCalm: sayCalm,
        underDialog: underDialog,
        wire: wire,
        screensOff: screensOff,
        shareSwitch: shareSwitch,
        lineText: lineText,
        stripMay: stripMay,
        pausedBy: pausedBy,
        aloneText: aloneText,
        Client: Client,
        notLiveLine: notLiveLine,
        seasonsApi: seasonsApi,
    };
});
