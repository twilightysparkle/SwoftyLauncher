// The addon's own room client (main.js), fed with a made-up room of test/rooms instead of a launcher. The preview page
// and the store's test share it, so both run the client that players run.
(function (root) {
    "use strict";

    function clientOf(source, xhr) {
        var addon = null;
        var opened = source.replace("createLaunch: createLaunch,", "createLaunch: createLaunch, Client: Client,");
        if (opened === source)
            throw new Error("main.js no longer has the line this preview opens its client with");
        new Function("define", "XMLHttpRequest", opened)(function (_deps, make) { addon = make({}, {}); }, xhr);
        return addon.Client;
    }

    // The launcher's address, answered from the room: GET /state, GET /chat and the actions, each kept in `sent`.
    function bridge(room, sent) {
        function Xhr() { this.status = 0; this.responseText = ""; }
        Xhr.prototype.open = function (method, url) { this.method = method; this.path = url.replace(/^room:/, ""); };
        Xhr.prototype.send = function (body) {
            var self = this;
            var doc = room.doc;
            if (self.path === "/chat")
                doc = room.chat || { lines: [], ready: true, error: null, send_error: null };
            if (self.method === "POST")
                sent.push({ path: self.path, body: JSON.parse(body) });
            var refused = self.method === "POST" && room.refuse;
            Promise.resolve().then(function () {
                if (!doc)
                    return self.onerror();
                self.status = refused ? 409 : 200;
                self.responseText = JSON.stringify(refused ? { error: room.refuse } : doc);
                self.onload();
            });
        };
        return Xhr;
    }

    function socket(room, sent) {
        var on = {};
        return {
            on: function (name, fn) { on[name] = fn; },
            emit: function (name, data) { if (on[name]) on[name](data); },
            call: function (method, args) {
                if (method !== "state" && method.indexOf("gate.") !== 0)
                    sent.push({ method: method, args: args });
                if (method === "racecontrol.entrants")
                    return Promise.resolve(room.entrants || { race: null, entries: [] });
                if (method !== "state" && room.refuse)
                    return Promise.resolve({ status: "refused", reason: room.refuse });
                return Promise.resolve(room.doc ? { status: "ok", result: room.doc } : { status: "unavailable" });
            }
        };
    }

    // `std` needs `every`; its options and native parts come from here. Returns { client, sent, socket }.
    function open(source, room, std) {
        var sent = [];
        var plug = socket(room, sent);
        var Client = clientOf(source, bridge(room, sent));
        std.options = { bridge: room.bridge === false ? "" : "room:", chat_send: true };
        std.native = {
            available: true, state: "ready", plugin: function () { return plug; },
            on: function () { return { remove: function () { } }; }, off: function () { },
            call: function () { return Promise.resolve({ status: "unavailable", reason: "no game" }); }
        };
        var client = new Client(std);
        client.topicIds = {};
        if (room.doc)
            client.take(room.doc, true);
        Object.assign(client, room.client || {});
        return { client: client, sent: sent, socket: plug };
    }

    root.RoomPreview = { open: open };
})(typeof globalThis !== "undefined" ? globalThis : window);
