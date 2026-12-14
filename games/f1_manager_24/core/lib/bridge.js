// The options bridge: the launcher's loopback endpoint that holds every addon's option values while the game runs.
// Each Gameface view has its own localStorage, so this is how a change made in one view reaches the others and the
// launcher. GET returns { options: { <addon>: { <key>: value } } }; POST { addon, key, value } saves one and returns
// the same. One poll at a time, once a second, through the core's loopback queue (lib/http.js) like every POST; a poll
// the queue drops is tried again a second later, a save still waiting when the same option changes again gives way to
// the newer one, and a reply that started before a newer local change is dropped.
define(["require", "exports", "./http", "./quiet"], function (require, exports, http, quiet) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    const POLL_MS = 1000;
    const RETRY_MAX_MS = 10000;
    let url = null;
    let handlers = null;
    let busy = false;
    let timer = 0;
    let failures = 0;
    let connected = false;
    let generation = 0;

    function request(method, body, done, key) {
        http.request(method, url, body, undefined, key).then((reply) => {
            if (reply.status !== 200)
                return done(http.failure(reply));
            if (reply.json === null)
                return done(new Error("the reply is not JSON"));
            if (!reply.json || !reply.json.options || typeof reply.json.options !== "object")
                return done(new Error("the reply has no options"));
            done(null, reply.json.options);
        }, (err) => done(err));
    }

    function report(err) {
        if (err) {
            failures++;
            if (failures === 1)
                handlers.status(false, err);
            connected = false;
            return;
        }
        if (!connected) {
            connected = true;
            handlers.status(true, null);
        }
        failures = 0;
    }

    function schedule(ms) {
        clearTimeout(timer);
        timer = setTimeout(poll, ms);
    }

    function poll() {
        if (!url)
            return;
        if (busy || quiet.gate("the options poll"))
            return schedule(POLL_MS);
        busy = true;
        const started = generation;
        request("GET", undefined, (err, options) => {
            busy = false;
            if (err && err.dropped)
                return schedule(POLL_MS);
            report(err);
            if (!err && started === generation)
                handlers.state(options);
            schedule(err ? Math.min(RETRY_MAX_MS, POLL_MS * Math.pow(2, failures)) : POLL_MS);
        }, "options.poll");
    }

    function set(addon, key, value) {
        if (!url)
            return false;
        const sent = ++generation;
        request("POST", { addon, key, value }, (err, options) => {
            if (err && err.replaced)
                return;
            if (err && (err.dropped || (err.status >= 400 && err.status < 500))) {
                handlers.refused(addon, key, err);
                return;
            }
            report(err);
            if (!err && sent === generation)
                handlers.state(options);
        }, "options.set " + addon + "/" + key);
        return true;
    }

    function start(address, on) {
        url = http.loopback(address);
        if (!url)
            return false;
        handlers = on;
        schedule(0);
        return true;
    }

    exports.start = start;
    exports.set = set;
    exports.configured = () => !!url;
    exports.connected = () => connected;
});
