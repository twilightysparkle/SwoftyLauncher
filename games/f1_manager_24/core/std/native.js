// Swofty Std native (STD-native.md, std 1.1): the game's native half, reached over ONE WebSocket per view. The
// socket is the one lib/native.js's connect() finds (the port probe, each port's opening a job of the core's loopback
// queue) and hands over with the hello already answered as call 1; it stays open and carries every call and event, so
// orders and live notices never wait behind a loopback XHR. It opens at the first use by any addon (ready, call, on or a
// wrapper), or at the view's boot for a manifest with a `native` list.
// With the API switched off (setOpen), an addon reaches only the capabilities its manifest lists (`game` and plugins
// for any addon that lists one), and the rest of this about every addon does not hold. When it closes, calls in flight answer unavailable and
// connect() looks again, then again with a backoff while nothing answers; a call waits for a look in progress and
// otherwise answers unavailable at once. Calls carry the calling addon's id. Every addon reaches all of it, and the
// native side answers what it can't do. Orders the player gives in the race weekend (the game's engine.trigger) are
// reported as race.local_command, to the addons that listen and to the core for its other connections, on behalf of the
// first addon that uses race.control.
define(["require", "exports", "../lib/native", "../lib/log", "../lib/trigger"], function (require, exports, probe, log, trigger) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    const CORE_ADDON = "swofty.core";
    const FIRST_CALL_ID = 2;
    const RECONNECT_MS = 500;
    const RETRY_MS = [10000, 30000, 60000];
    const MAX_IN_FLIGHT = 16;
    const MAX_MESSAGE = 60 * 1024 * 1024;
    const BUFFERED_LIMIT = 4 * 1024 * 1024;
    const CAPABILITIES = ["game", "career.live", "career.humans", "career.flow", "race.read", "race.control", "race.puppet", "track.slots"];
    const BOOT_ONLY = ["track.slots"];
    const EVENTS = {
        state_changed: "game", career_loaded: "game", career_unloaded: "game", day_advanced: "game",
        weekend_stage_changed: "game", session_started: "game", session_ended: "game",
        continue_pressed: "career.flow", advanced: "career.flow",
        deadline_handled: "career.humans",
        "career.load_waits": "career.live", "career.page_ask": "career.live", "career.load_failed": "career.live",
        "race.tick": "race.read", "race.pose": "race.read",
        "race.local_command": "race.control",
        "race.puppet_feed": "race.puppet",
    };
    const URGENT = ["career.flow", "race.control", "race.puppet"];
    const CONNECTION = "connection";
    const LOCAL_COMMAND = "race.local_command";
    const ORDERS = {
        DriverCommandPaceChange: "pace",
        DriverCommandERSStrategyChange: "ers",
        DriverCommandLiftAndCoastChange: "lift_coast",
        DriverCommandDriveInClearAirChange: "clear_air",
        DriverCommandAvoidKerbsChange: "kerbs",
        DriverCommandDefenceStrategyChange: "defend",
        DriverCommandOvertakeStrategyChange: "attack",
        DriverCommandERSOvertakeAssistChange: "ers_overtake",
        DriverCommandAllowTeamMatePast: "team_orders",
        StrategySetActiveStrategy: "strategy",
        StrategyUpdateStrategy: "strategy_update",
        StrategyDeleteStrategy: "strategy_delete",
        DriverCommandDelegationChange: "delegation",
        PitStopCallInCar: "pit_call_in",
        PitStopCancelCallInCar: "pit_cancel",
        CancelPitStopRequest: "pit_cancel",
        DriverCommandDelayPitByOneLap: "delay_pit",
        DriverCommandDelayPitByOneLapIfCarInfrontPits: "delay_pit_if_infront",
        DriverCommandPitOnSafetyCar: "pit_on_sc",
        DriverCommandRetireCar: "retire",
        PitStopReleaseRequested: "pit_release",
        PitStopRequested: "pit_request",
        SelectedTyreChanged: "tyre_select",
        FuelLoadChange: "fuel_load",
        UpdateCarSetup: "setup_update",
        SetPreviewCarSetup: "setup_preview",
        SubmitActiveSessionSetup: "setup_submit",
        CancelActiveSessionSetup: "setup_cancel",
        RevertToBestSetup: "setup_best",
        QualifyingSetFlyingLapCount: "run_plan",
        QualifyingSetIncludeCooldownLaps: "run_plan",
        QualifyingSetAdditionalLapsOfFuel: "run_plan",
        StopAutomaticMode: "auto_stop",
        QualifyingSetReplacePart: "quali_replace_part",
        CommsResponse: "radio",
        CarDriverLoadoutUpdated: "car_driver",
        SetPlaybackRate: "playback_rate",
        SimPauseChange: "pause",
    };
    // The game names the seat (1 or 2) of the driver its player picks, and the core finds the car.
    const NO_CAR = ["SetPlaybackRate", "SimPauseChange", "CarDriverLoadoutUpdated"];

    let open = false;
    let wanted = false;
    let state = "idle";
    let why = "Swofty Std native is not looked for yet";
    let hello = null;
    let port = 0;
    let socket = null;
    let nextId = FIRST_CALL_ID;
    let attempts = 0;
    let retryTimer = 0;
    let discovery = null;
    let firstDone = null;
    const first = new Promise((resolve) => { firstDone = resolve; });
    const pending = new Map();
    const waiting = [];
    const listeners = new Map();
    let reportLocal = true;
    let reporter = null;
    let ordersWatch = null;
    const firstUse = [];
    const announced = new Set();

    function setState(next, reason) {
        const changed = next !== state || (reason || "") !== why;
        state = next;
        why = reason || "";
        if (changed)
            dispatch(CONNECTION, { available: available(), state, reason: why, port: port || null });
    }

    function available() {
        return state === "open" && !!hello;
    }

    function dispatch(event, data) {
        const list = listeners.get(event);
        if (!list)
            return;
        for (const l of list.slice()) {
            try {
                l.fn(data, event);
            }
            catch (e) {
                log.scoped(l.owner).error("native event " + event + " listener failed", e);
            }
        }
    }

    function listen(event, fn, owner) {
        if (!listeners.has(event))
            listeners.set(event, []);
        const entry = { fn, owner };
        listeners.get(event).push(entry);
        if (event === LOCAL_COMMAND)
            hookOrders();
        return {
            remove() {
                const list = listeners.get(event);
                const i = list ? list.indexOf(entry) : -1;
                if (i >= 0)
                    list.splice(i, 1);
            },
        };
    }

    // The core puts in an event's hooks only once it hears that someone listens, once a name on each connection.
    function announce(event, addon) {
        if (!open || !socket || event === CONNECTION || announced.has(event))
            return;
        announced.add(event);
        const ws = socket;
        new Promise((resolve) => waiting.unshift({ addon, capability: "", method: "listen", args: { event }, urgent: true, resolve })).then((r) => {
            if (socket !== ws || r.status === "ok" || (r.status === "refused" && String(r.reason).indexOf("unknown core method") >= 0))
                return;
            log.scoped(addon).warn("native event " + event + " doesn't fire: " + r.status + (r.reason ? " (" + r.reason + ")" : ""));
        });
    }

    function announceAll() {
        announced.clear();
        for (const [event, list] of listeners) {
            const first = list.find((l) => l.owner !== CORE_ADDON);
            if (first)
                announce(event, first.owner);
        }
    }

    function failed() {
        discovery = null;
        attempts++;
        hello = null;
        const noSocket = typeof WebSocket === "undefined";
        setState("absent", noSocket ? "this view has no WebSocket" : "Swofty Std native is not running");
        firstDone(false);
        flush();
        if (noSocket) {
            probe.hello().then((h) => {
                hello = h;
                if (h)
                    setState("hello", "this view has no WebSocket, so it read the hello only");
            });
            return false;
        }
        retryTimer = setTimeout(discover, RETRY_MS[Math.min(attempts, RETRY_MS.length) - 1]);
        return false;
    }

    function discover() {
        if (discovery || socket)
            return discovery || Promise.resolve(true);
        clearTimeout(retryTimer);
        setState("probing", "looking for Swofty Std native");
        discovery = probe.connect().then((found) => {
            if (!found || !found.socket)
                return failed();
            discovery = null;
            attempts = 0;
            port = found.port;
            hello = found.hello;
            attach(found.socket);
            announceAll();
            setState("open", "");
            firstDone(true);
            flush();
            return true;
        }, failed);
        return discovery;
    }

    function attach(ws) {
        socket = ws;
        nextId = FIRST_CALL_ID;
        reportLocal = true;
        ws.onmessage = (e) => receive(ws, e.data);
        ws.onclose = () => lost(ws, "the connection to Swofty Std native closed");
        ws.onerror = () => lost(ws, "the connection to Swofty Std native failed");
    }

    function lost(ws, reason) {
        if (socket !== ws)
            return;
        socket = null;
        try {
            ws.close();
        }
        catch (e) { }
        const calls = Array.from(pending.values());
        pending.clear();
        setState("down", reason);
        for (const c of calls)
            c.resolve({ status: "unavailable", reason, result: null });
        attempts = 0;
        retryTimer = setTimeout(discover, RECONNECT_MS);
    }

    function receive(ws, text) {
        let msg = null;
        try {
            msg = JSON.parse(text);
        }
        catch (e) {
            log.core.warn("Swofty Std native sent a message that is not JSON");
            return;
        }
        if (!msg || typeof msg !== "object")
            return;
        if (typeof msg.event === "string") {
            dispatch(msg.event, msg.data === undefined ? null : msg.data);
            return;
        }
        if (msg.id === null) {
            log.core.warn("Swofty Std native refused a call: " + (msg.reason || msg.status));
            return;
        }
        const call = pending.get(msg.id);
        if (!call)
            return;
        pending.delete(msg.id);
        call.resolve({ status: String(msg.status || "failed"), reason: msg.reason || null, result: msg.result === undefined ? null : msg.result });
        flush();
    }

    function flush() {
        while (socket && waiting.length && pending.size < MAX_IN_FLIGHT) {
            const i = waiting.findIndex((c) => c.urgent);
            const urgent = i >= 0;
            if (!urgent && socket.bufferedAmount > BUFFERED_LIMIT)
                return;
            send(waiting.splice(urgent ? i : 0, 1)[0]);
        }
        if (!socket && waiting.length && state !== "probing") {
            for (const c of waiting.splice(0))
                c.resolve({ status: "unavailable", reason: why, result: null });
        }
    }

    function send(call) {
        const id = nextId++;
        const text = JSON.stringify({ id, addon: call.addon, capability: call.capability, method: call.method, args: call.args === undefined ? null : call.args });
        if (text.length > MAX_MESSAGE) {
            call.resolve({ status: "refused", reason: "the call is " + Math.round(text.length / 1048576) + " MB, more than the bridge takes", result: null });
            return;
        }
        pending.set(id, call);
        try {
            socket.send(text);
        }
        catch (e) {
            pending.delete(id);
            call.resolve({ status: "failed", reason: "sending the call failed: " + (e && e.message || e), result: null });
        }
    }

    function enqueue(addon, capability, method, args) {
        return new Promise((resolve) => {
            // Log lines wait behind the calls that do something.
            const urgent = method !== "log" && (capability === "" || capability.indexOf("plugin:") === 0 || URGENT.indexOf(capability) >= 0);
            waiting.push({ addon, capability, method, args, urgent, resolve });
            if (!socket && state === "idle")
                want();
            flush();
        });
    }

    function want() {
        if (!wanted) {
            wanted = true;
            for (const fn of firstUse.splice(0))
                fn();
        }
        return discover();
    }

    function onFirstUse(fn) {
        if (wanted)
            fn();
        else
            firstUse.push(fn);
    }

    function uses(addon, capability) {
        if (!open || capability !== "race.control" || reporter)
            return;
        reporter = addon;
        hookOrders();
    }

    function setOpen(value) {
        open = value === true;
    }

    function allows(list, capability) {
        if (open)
            return !!capability;
        if (capability === "game" || capability.indexOf("plugin:") === 0)
            return wantsSocket(list);
        return list.indexOf(capability) >= 0;
    }

    function eventAllowed(list, event) {
        if (open || event === CONNECTION)
            return true;
        const cap = EVENTS[event];
        return cap ? allows(list, cap) : wantsSocket(list);
    }

    function refusal(addon, capability) {
        return addon + " did not list " + capability + " in its manifest's native permissions";
    }

    function capabilityMap(list, addon) {
        const caps = hello && hello.capabilities && typeof hello.capabilities === "object" ? hello.capabilities : {};
        const out = {};
        for (const name of CAPABILITIES.concat(Object.keys(caps))) {
            if (Object.prototype.hasOwnProperty.call(out, name))
                continue;
            const s = typeof caps[name] === "string" ? caps[name] : (hello ? "unavailable: not in this build of Swofty Std native" : "unavailable: " + (why || "Swofty Std native is not running"));
            out[name] = s === "ok" && !allows(list, name) ? "unavailable: " + refusal(addon, name) : s;
        }
        return out;
    }

    function forAddon(addon, native, own) {
        const list = Array.isArray(native) ? native.filter((n) => typeof n === "string") : [];
        const keep = (handle) => (typeof own === "function" ? own(handle) : handle);
        const refused = (reason) => Promise.resolve({ status: "refused", reason, result: null });
        const call = (capability, method, args) => {
            const cap = String(capability || "");
            if (!cap)
                return refused("a call names its capability");
            if (!allows(list, cap))
                return refused(cap.indexOf("plugin:") === 0 ? addon + " lists no native permissions, so it can't call native plugins" : refusal(addon, cap));
            uses(addon, cap);
            return enqueue(addon, cap, String(method || ""), args);
        };
        const on = (event, fn) => {
            const name = String(event || "");
            if (typeof fn !== "function")
                return { remove() { } };
            if (!eventAllowed(list, name)) {
                log.scoped(addon).warn("native event " + name + " needs " + (EVENTS[name] || "a native permission") + " in the manifest's native list: it never fires for " + addon);
                return { remove() { } };
            }
            if (!wanted && (open || (wantsSocket(list) && name !== CONNECTION)))
                want();
            if (name === LOCAL_COMMAND)
                uses(addon, "race.control");
            const handle = keep(listen(name, fn, addon));
            announce(name, addon);
            flush();
            return handle;
        };
        return Object.freeze({
            get available() { return available(); },
            get state() { return state; },
            get reason() { return why; },
            get capabilities() { return capabilityMap(list, addon); },
            get session() { return hello && hello.session ? JSON.parse(JSON.stringify(hello.session)) : { state: "none", capabilities: [] }; },
            get build() { return hello ? hello.build || null : null; },
            get version() { return hello ? hello.version || null : null; },
            get permissions() { return (open ? CAPABILITIES : list).slice(); },
            get ready() { return open || wantsSocket(list) ? want().then(() => available()) : (wanted ? first : Promise.resolve(false)); },
            status(capability) { return capabilityMap(list, addon)[capability] || "unavailable: no capability " + capability; },
            allows(capability) { return allows(list, String(capability || "")); },
            call,
            release(capability) {
                const cap = String(capability || "");
                if (!cap)
                    return refused("a release names its capability");
                return open || wantsSocket(list) ? enqueue(addon, "", "release", { capability: cap }) : refused(refusal(addon, cap));
            },
            on,
            off(event, fn) {
                const l = listeners.get(String(event || ""));
                if (!l)
                    return;
                const i = l.findIndex((x) => x.fn === fn && x.owner === addon);
                if (i >= 0)
                    l.splice(i, 1);
            },
            plugin(name) {
                const target = "plugin:" + String(name || "");
                return Object.freeze({
                    call: (method, args) => call(target, method, args),
                    on: (event, fn) => on(String(name) + "." + String(event || ""), fn),
                });
            },
        });
    }

    function carOf(args) {
        const v = args[0];
        return typeof v === "number" && v >= 0 ? v : null;
    }

    function pitRequest(rest) {
        const out = {};
        if (rest[0])
            out.tyre = rest[1];
        if (rest[2])
            out.parts = true;
        if (rest[3])
            out.penalty = true;
        return out;
    }

    function orderArgs(name, args) {
        const rest = args.slice(NO_CAR.indexOf(name) >= 0 ? 0 : 1);
        switch (name) {
            case "PitStopCallInCar": return { value: true, reason: rest.length ? rest[0] : null };
            case "PitStopCancelCallInCar":
            case "CancelPitStopRequest":
            case "StrategyUpdateStrategy":
            case "DriverCommandRetireCar":
            case "PitStopReleaseRequested": return { value: true };
            case "CommsResponse": return { accept: !!rest[0], dilemma: rest.length > 1 ? rest[1] : null };
            case "PitStopRequested": return pitRequest(rest);
            case "FuelLoadChange": return typeof rest[1] === "number" && isFinite(rest[1]) ? { fuel: rest[0], laps: rest[1] } : { fuel: rest[0] };
            case "QualifyingSetReplacePart": return { part: rest[0], replace: rest.length > 1 ? !!rest[1] : true };
            case "SubmitActiveSessionSetup":
            case "CancelActiveSessionSetup":
            case "RevertToBestSetup":
            case "StopAutomaticMode": return {};
            case "CarDriverLoadoutUpdated": return { seat: rest[0], driver: Number(rest[1]) };
            case "SimPauseChange": return { value: rest[0], layer: rest.length > 1 ? rest[1] : null };
            default:
                return rest.length === 1 && (typeof rest[0] === "number" || typeof rest[0] === "boolean") ? { value: rest[0] } : { values: rest };
        }
    }

    function localOrder(args) {
        const name = args[0];
        const command = typeof name === "string" ? ORDERS[name] : null;
        if (!command)
            return;
        const rest = Array.prototype.slice.call(args, 1);
        const data = { car: NO_CAR.indexOf(name) >= 0 ? null : carOf(rest), command, args: orderArgs(name, rest), event: name, at: Date.now() };
        dispatch(LOCAL_COMMAND, data);
        if (socket && reportLocal && reporter) {
            enqueue(reporter, "", "local_command", data).then((r) => {
                if (reportLocal && (r.status === "refused" || r.status === "unavailable")) {
                    reportLocal = false;
                    log.core.info("Swofty Std native doesn't take the race orders " + reporter + " reports (" + r.status + (r.reason ? ": " + r.reason : "") + "): they reach this view's addons only");
                }
            });
        }
    }

    function hookOrders() {
        if (!ordersWatch)
            ordersWatch = trigger.watch(localOrder, "the game's race orders");
        return trigger.hooked();
    }

    function start(opts) {
        const o = opts || {};
        if (typeof o.orders === "string" && o.orders)
            reporter = o.orders;
        if (o.orders)
            hookOrders();
        return o.keep ? want() : Promise.resolve(available());
    }

    function readHello() {
        const copy = () => (hello ? JSON.parse(JSON.stringify(hello)) : null);
        if (!wanted)
            return probe.hello();
        return (discovery || Promise.resolve()).then(copy);
    }

    function wantsSocket(list) {
        return list.some((n) => BOOT_ONLY.indexOf(n) < 0);
    }

    exports.CAPABILITIES = CAPABILITIES;
    exports.wantsSocket = wantsSocket;
    exports.EVENTS = EVENTS;
    exports.setOpen = setOpen;
    exports.isOpen = () => open;
    exports.ORDERS = ORDERS;
    exports.start = start;
    exports.hello = readHello;
    exports.bePatient = probe.bePatient;
    exports.first = first;
    exports.onFirstUse = onFirstUse;
    exports.forAddon = forAddon;
    exports.available = available;
    exports.hookOrders = hookOrders;
    // A call the std lib itself makes on behalf of `addon`.
    exports.callFor = enqueue;
    // For the core itself: it opens no socket, so it hears only what an addon's use of it brings.
    exports.listen = (event, fn) => listen(event, fn, CORE_ADDON);
    exports.onConnection = (fn) => listen(CONNECTION, fn, CORE_ADDON);
    // The core's own word to the native side, which a view without a connection keeps to itself.
    exports.tell = (method, args) => { if (available()) enqueue(CORE_ADDON, "", method, args); };

    // A line for native.log. A core older than the call refuses it once, and no more are sent. The limits are the core's,
    // held here too so that a chatty addon can't grow the queue.
    const LOG_BURST = 100, LOG_PER_SECOND = 5, LOG_KEPT_BURST = 20, LOG_QUEUED = 100;
    let logRefused = false;
    let logTokens = LOG_BURST;
    let logAt = 0;
    let logDropped = 0;

    function sendLog(level, source, text) {
        enqueue(CORE_ADDON, "", "log", { level, source, text }).then((r) => {
            if (r.status === "refused" && String(r.reason).indexOf("unknown core method") >= 0)
                logRefused = true;
        });
    }

    exports.log = (line) => {
        if (!available())
            return false;
        if (logRefused)
            return true;
        const now = Date.now();
        if (logAt)
            logTokens = Math.min(LOG_BURST, logTokens + (now - logAt) / 1000 * LOG_PER_SECOND);
        logAt = now;
        const kept = line.level !== "info" || line.tag === "core";
        if (logTokens < (kept ? 1 : 1 + LOG_KEPT_BURST) || waiting.filter((c) => c.method === "log").length >= LOG_QUEUED) {
            ++logDropped;
            return true;
        }
        if (logDropped) {
            sendLog("info", "core", "suppressed " + logDropped + " lines that came too fast");
            logDropped = 0;
        }
        logTokens -= 1;
        sendLog(line.level, line.tag, line.message.slice(0, 1000));
        return true;
    };
    exports.state = () => ({ state, reason: why, port: port || null, inFlight: pending.size, waiting: waiting.length, ordersHooked: !!ordersWatch && trigger.hooked() });
});
