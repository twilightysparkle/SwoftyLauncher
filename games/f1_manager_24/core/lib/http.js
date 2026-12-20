// Loopback and coui:// requests for the core: one XMLHttpRequest wrapper with a timeout, used by the options bridge,
// the registry read, the log sink, the main menu's home panel and the native hello. Every request to 127.0.0.1 (and
// every other loopback job handed to exclusive(), such as a WebSocket probe or a picture load) runs one at a time
// through a single queue, since overlapping loopback requests have deadlocked the game thread inside the engine's
// HTTP tick (STD-native.md). A request that times out is aborted and the next one starts; any job still running a
// second after its limit is given up the same way. At most QUEUE_CAP jobs wait:
// a job with a `key` (a poll, or a save of one option) replaces a waiting job with the same key, and when the queue is
// full the oldest waiting keyed job is dropped; with none to drop, the new job is refused. Dropped and refused jobs
// reject with `dropped` set, and a replaced one also with `replaced`. guardPage() puts every other asynchronous
// XMLHttpRequest the view sends to 127.0.0.1 (an addon's own, say) in the same queue: its send() waits for its turn,
// it is aborted when it outlives its own timeout or TIMEOUT_MS, and it is never refused or dropped.
define(["require", "exports"], function (require, exports) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    const TIMEOUT_MS = 5000;
    const QUEUE_CAP = 8;
    const LOOPBACK = /^(https?|wss?):\/\/(127\.0\.0\.1|localhost)(:\d+)?(?:[/?#]|$)/i;
    const waiting = [];
    let active = null;
    let own = false;
    const stats = { started: 0, finished: 0, timedOut: 0, dropped: 0, refused: 0, maxWaiting: 0 };

    function dropped(message, replaced) {
        const err = new Error(message);
        err.dropped = true;
        err.replaced = !!replaced;
        return err;
    }

    function pump() {
        if (active || !waiting.length)
            return;
        const job = waiting.shift();
        active = job;
        stats.started++;
        let released = false;
        let watchdog = 0;
        const release = () => {
            if (released)
                return;
            released = true;
            clearTimeout(watchdog);
            stats.finished++;
            active = null;
            pump();
        };
        watchdog = setTimeout(() => {
            stats.timedOut++;
            job.reject(new Error("no answer in " + job.limit / 1000 + " s"));
            release();
        }, job.limit + 1000);
        let promise;
        try {
            promise = Promise.resolve(job.run());
        }
        catch (e) {
            promise = Promise.reject(e);
        }
        promise.then(job.resolve, job.reject).then(release);
    }

    function exclusive(run, key, limitMs, always) {
        return new Promise((resolve, reject) => {
            const job = { run, key: key || null, limit: limitMs || TIMEOUT_MS, resolve, reject };
            if (job.key) {
                const same = waiting.findIndex((j) => j.key === job.key);
                if (same >= 0) {
                    stats.dropped++;
                    waiting.splice(same, 1)[0].reject(dropped("replaced by a newer " + job.key, true));
                }
            }
            if (waiting.length >= QUEUE_CAP) {
                const oldest = waiting.findIndex((j) => j.key);
                if (oldest >= 0) {
                    stats.dropped++;
                    waiting.splice(oldest, 1)[0].reject(dropped("dropped from a full loopback queue"));
                }
                else if (!always) {
                    stats.refused++;
                    reject(dropped("the loopback queue is full"));
                    return;
                }
            }
            waiting.push(job);
            stats.maxWaiting = Math.max(stats.maxWaiting, waiting.length);
            pump();
        });
    }

    function send(method, url, body, limit) {
        return new Promise((resolve, reject) => {
            let finished = false;
            let guard = 0;
            let xhr = null;
            const finish = (err, reply) => {
                if (finished)
                    return;
                finished = true;
                clearTimeout(guard);
                if (err)
                    reject(err);
                else
                    resolve(reply);
            };
            if (limit) {
                guard = setTimeout(() => {
                    stats.timedOut++;
                    finish(new Error("no reply in " + limit / 1000 + " s"));
                    try {
                        if (xhr)
                            xhr.abort();
                    }
                    catch (e) { }
                }, limit);
            }
            try {
                xhr = new XMLHttpRequest();
                own = true;
                try {
                    xhr.open(method, url, true);
                }
                finally {
                    own = false;
                }
                if (body !== undefined)
                    xhr.setRequestHeader("Content-Type", "text/plain");
                xhr.onreadystatechange = () => {
                    if (xhr.readyState !== 4)
                        return;
                    let json = null;
                    try {
                        json = JSON.parse(xhr.responseText);
                    }
                    catch (e) { }
                    finish(null, { status: xhr.status, text: xhr.responseText, json });
                };
                xhr.send(body === undefined ? null : (typeof body === "string" ? body : JSON.stringify(body)));
            }
            catch (e) {
                finish(e);
            }
        });
    }

    function guardPage() {
        if (typeof XMLHttpRequest === "undefined")
            return false;
        const proto = XMLHttpRequest.prototype;
        if (proto.__swoftyQueue)
            return true;
        const open = proto.open;
        const send = proto.send;
        const abort = proto.abort;
        proto.open = function (method, url, async) {
            this.__swoftyLoop = !own && async !== false && isLoopback(String(url));
            this.__swoftyCancelled = false;
            this.__swoftyRequest = {};
            return open.apply(this, arguments);
        };
        proto.abort = function () {
            this.__swoftyCancelled = true;
            return abort.apply(this, arguments);
        };
        proto.send = function (body) {
            if (!this.__swoftyLoop)
                return send.apply(this, arguments);
            const xhr = this;
            const request = xhr.__swoftyRequest;
            xhr.__swoftyCancelled = false;
            const limit = xhr.timeout > 0 ? xhr.timeout : TIMEOUT_MS;
            exclusive(() => new Promise((resolve, reject) => {
                if (xhr.__swoftyCancelled || xhr.__swoftyRequest !== request)
                    return resolve();
                let guard = 0;
                const finish = () => {
                    clearTimeout(guard);
                    xhr.removeEventListener("loadend", finish);
                    resolve();
                };
                xhr.addEventListener("loadend", finish);
                guard = setTimeout(() => {
                    stats.timedOut++;
                    try {
                        if (xhr.__swoftyRequest === request)
                            abort.call(xhr);
                    }
                    catch (e) { }
                    finish();
                }, xhr.timeout > 0 ? limit + 500 : limit);
                try {
                    send.call(xhr, body);
                }
                catch (e) {
                    clearTimeout(guard);
                    xhr.removeEventListener("loadend", finish);
                    reject(e);
                }
            }), null, limit, true).catch(() => { });
        };
        proto.__swoftyQueue = true;
        return true;
    }

    function isLoopback(url) {
        return typeof url === "string" && LOOPBACK.test(url);
    }

    function request(method, url, body, timeoutMs, key) {
        const limit = timeoutMs === undefined ? TIMEOUT_MS : timeoutMs;
        if (!isLoopback(url))
            return send(method, url, body, limit);
        return exclusive(() => send(method, url, body, limit || TIMEOUT_MS), key, limit || TIMEOUT_MS);
    }

    function failure(reply) {
        const err = new Error("HTTP " + reply.status + (reply.json && reply.json.error ? ": " + reply.json.error : ""));
        err.status = reply.status;
        return err;
    }

    function readText(url) {
        return request("GET", url, undefined, 0).then((reply) => {
            if ((reply.status === 0 || (reply.status >= 200 && reply.status < 300)) && reply.text)
                return reply.text;
            throw new Error("status " + reply.status);
        });
    }

    function loopback(url) {
        return typeof url === "string" && /^http:\/\/127\.0\.0\.1:\d+\//.test(url) ? url : null;
    }

    exports.request = request;
    exports.exclusive = exclusive;
    exports.guardPage = guardPage;
    exports.isLoopback = isLoopback;
    exports.failure = failure;
    exports.readText = readText;
    exports.loopback = loopback;
    exports.stats = () => Object.assign({ waiting: waiting.length, active: active ? 1 : 0 }, stats);
    exports.QUEUE_CAP = QUEUE_CAP;
    exports.TIMEOUT_MS = TIMEOUT_MS;
});
