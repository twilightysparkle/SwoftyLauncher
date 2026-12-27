// Swofty Std native's hello (STD-native.md), read by the core itself until lane mp's std.native lands in the runtime
// std: one WebSocket at a time to 127.0.0.1:47830-47839 at /swofty/std/hello, asking for the hello once. Only the
// opening and the hello run as a job of the core's loopback queue (lib/http.js); after that the socket is outside it.
// hello() closes the socket again. connect() keeps it open and hands it over ({ port, socket, hello }, with no handlers
// left on it) for std.native's one persistent socket. A probe waits for its turn in a full queue rather than skipping
// the port. hello() and the first connect() make three passes; each later connect() (a reconnect) makes one, starting
// at the port that answered last. Nothing found resolves to null. A page without WebSocket reads the hello with a
// plain GET (hello() only); there connect() answers null at once.
define(["require", "exports", "./http"], function (require, exports, http) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    const FIRST_PORT = 47830;
    const LAST_PORT = 47839;
    const PATH = "/swofty/std/hello";
    const NAME = "swofty-std-native";
    const PORT_TIMEOUT_MS = 2000;
    // The first port of a pass is the likely one, and the game can stand still for seconds while it loads.
    const LIKELY_TIMEOUT_MS = 6000;
    const PASSES = 3;
    const PASS_GAP_MS = 5000;
    let pending = null;
    let lastPort = 0;
    let connectTried = false;
    let patient = false;

    function ours(hello) {
        return hello && typeof hello === "object" && hello.name === NAME ? hello : null;
    }

    function overSocket(port, keep, limit) {
        return new Promise((resolve) => {
            let socket = null;
            let done = false;
            let timer = 0;
            const finish = (hello) => {
                if (done)
                    return;
                done = true;
                clearTimeout(timer);
                if (socket) {
                    socket.onopen = socket.onmessage = socket.onerror = socket.onclose = null;
                    if (keep && hello)
                        return resolve({ port, socket, hello });
                    try {
                        socket.close();
                    }
                    catch (e) { }
                }
                resolve(keep ? null : hello);
            };
            timer = setTimeout(() => finish(null), limit);
            try {
                socket = new WebSocket("ws://127.0.0.1:" + port + PATH);
                socket.onopen = () => socket.send(JSON.stringify({ id: 1, addon: "swofty.core", capability: "", method: "hello", args: null }));
                socket.onmessage = (e) => {
                    let reply = null;
                    try {
                        reply = JSON.parse(e.data);
                    }
                    catch (err) { }
                    if (reply && reply.id === 1)
                        finish(reply.status === "ok" ? ours(reply.result) : null);
                };
                socket.onerror = () => finish(null);
                socket.onclose = () => finish(null);
            }
            catch (e) {
                finish(null);
            }
        });
    }

    function overGet(port) {
        return http.request("GET", "http://127.0.0.1:" + port + PATH, undefined, PORT_TIMEOUT_MS)
            .then((reply) => (reply.status === 200 ? ours(reply.json) : null), () => null);
    }

    function ports(first) {
        const out = first ? [first] : [];
        for (let port = FIRST_PORT; port <= LAST_PORT; port++) {
            if (port !== first)
                out.push(port);
        }
        return out;
    }

    function scan(list, i, keep) {
        if (i >= list.length)
            return Promise.resolve(null);
        const port = list[i];
        const limit = patient && i === 0 ? LIKELY_TIMEOUT_MS : PORT_TIMEOUT_MS;
        const ask = typeof WebSocket !== "undefined" ? () => http.exclusive(() => overSocket(port, keep, limit), null, limit, true) : () => overGet(port);
        return ask().then((found) => found || scan(list, i + 1, keep), () => scan(list, i + 1, keep));
    }

    function attempt(n, passes, list, keep) {
        return scan(list, 0, keep).then((found) => {
            if (found || n + 1 >= passes)
                return found;
            return new Promise((resolve) => setTimeout(resolve, PASS_GAP_MS)).then(() => attempt(n + 1, passes, list, keep));
        });
    }

    function hello() {
        if (!pending)
            pending = attempt(0, PASSES, ports(0), false);
        return pending;
    }

    function connect() {
        if (typeof WebSocket === "undefined")
            return Promise.resolve(null);
        const passes = connectTried ? 1 : PASSES;
        connectTried = true;
        const opened = attempt(0, passes, ports(lastPort), true).then((c) => {
            if (c)
                lastPort = c.port;
            return c;
        });
        if (!pending)
            pending = opened.then((c) => (c ? c.hello : null));
        return opened;
    }

    exports.bePatient = (on) => { patient = !!on; };
    exports.hello = hello;
    exports.connect = connect;
});
