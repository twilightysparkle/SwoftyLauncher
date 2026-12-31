// The typed side of Swofty Std native for one addon: std.career, std.flow, the native members of std.race and
// std.tracks, each a thin wrapper of std.native.call(capability, method, args) with the core's method names
// (STD-native.md). They resolve to the call's result and reject with an Error carrying `status` and `reason` when the
// core answers anything but ok.
define(["require", "exports", "./tracks", "./gate"], function (require, exports, tracks, gate) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    function failure(capability, method, reply) {
        const err = new Error(capability + "." + method + ": " + reply.status + (reply.reason ? " (" + reply.reason + ")" : ""));
        err.status = reply.status;
        err.reason = reply.reason;
        err.result = reply.result;
        return err;
    }

    function caller(native) {
        return (capability, method, args) => native.call(capability, method, args).then((reply) => {
            if (reply.status !== "ok")
                throw failure(capability, method, reply);
            return reply.result;
        });
    }

    function bytesOf(data) {
        if (typeof data === "string")
            return data;
        if (data && typeof data.bytes === "string")
            return data.bytes;
        if (data && (data instanceof Uint8Array || data instanceof ArrayBuffer)) {
            const view = data instanceof Uint8Array ? data : new Uint8Array(data);
            let text = "";
            for (let i = 0; i < view.length; i += 0x8000)
                text += String.fromCharCode.apply(null, view.subarray(i, i + 0x8000));
            return btoa(text);
        }
        throw new Error("career.import takes the career as base64 text, { bytes }, a Uint8Array or an ArrayBuffer");
    }

    function career(native) {
        const call = caller(native);
        return Object.freeze({
            export: () => call("career.live", "export", null),
            import: (data, mode) => call("career.live", "import", { bytes: bytesOf(data), mode: mode === "reload" ? "reload" : "live" }),
            save: (name) => call("career.live", "save_slot", { name: String(name) }),
            load: (name) => call("career.live", "load_slot", { name: String(name) }),
            setHumanTeams: (teams) => call("career.humans", "set_human_teams", (teams || []).map(Number)),
            humanTeams: () => call("career.humans", "human_teams", null),
            onDeadline: (fn) => native.on("deadline_handled", fn),
        });
    }

    function flow(native) {
        const call = caller(native);
        return Object.freeze({
            hold: (reason) => call("career.flow", "hold", { reason: String(reason || "") }),
            release: () => call("career.flow", "release", null),
            advanceTo: (day) => call("career.flow", "advance_to", { day: Math.floor(Number(day)) }),
            closeBlockers: () => call("career.flow", "close_blockers", null),
            onContinue: (fn) => native.on("continue_pressed", fn),
            onAdvanced: (fn) => native.on("advanced", fn),
        });
    }

    function race(native, view) {
        const call = caller(native);
        const out = Object.defineProperties({}, Object.getOwnPropertyDescriptors(view));
        out.frame = () => call("race.read", "frame", null);
        out.onTick = (fn) => native.on("race.tick", fn);
        out.onPose = (fn) => native.on("race.pose", fn);
        out.command = (car, command, args) => call("race.control", "command", { car: Number(car), command: String(command), args: args === undefined ? null : args });
        out.setControllers = (map) => call("race.control", "set_controllers", map || {});
        out.noPauseLayers = (layers) => call("race.control", "no_pause_layers", (layers || []).map((layer) => (typeof layer === "string" ? layer : Number(layer))));
        out.onLocalCommand = (fn) => native.on("race.local_command", fn);
        out.puppet = Object.freeze({
            begin: () => call("race.puppet", "begin", null).then((result) => {
                gate.drop("race.puppet begin");
                return result;
            }),
            end: () => call("race.puppet", "end", null),
            apply: (frame, poses) => call("race.puppet", "apply", { frame, poses: poses || null }),
            incidents: (on) => call("race.puppet", "incidents", { on: !!on }),
        });
        return Object.freeze(out);
    }

    function trackSlots() {
        return Object.freeze({
            get status() { return tracks.slotStatus() || "unavailable: not read in this view"; },
            get added() { return tracks.slotIds(); },
            get list() { return tracks.slotList(); },
            allowed: (id) => tracks.allowed(id),
        });
    }

    exports.career = career;
    exports.flow = flow;
    exports.race = race;
    exports.tracks = trackSlots;
    exports.failure = failure;
});
