"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

test("discard queued request bodies when an addon reopens its XHR", async () => {
    const sent = [];
    class XHR {
        constructor() { this.listeners = new Set(); }
        open(_, url) { this.url = url; }
        abort() {}
        addEventListener(_, fn) { this.listeners.add(fn); }
        removeEventListener(_, fn) { this.listeners.delete(fn); }
        send(body) {
            sent.push([this.url, body]);
            this.listeners.forEach(fn => fn());
        }
    }
    const api = {};
    const file = path.join(__dirname, "../core/lib/http.js");
    new Function("define", "XMLHttpRequest", fs.readFileSync(file, "utf8"))(
        (_, factory) => factory(null, api, {}), XHR
    );

    api.guardPage();
    let release;
    const first = api.exclusive(() => new Promise(resolve => { release = resolve; }));
    const xhr = new XHR();
    xhr.open("POST", "http://localhost/old");
    xhr.send("old");
    xhr.abort();
    xhr.open("POST", "http://localhost/new");
    xhr.send("new");
    release();
    await first;
    await api.exclusive(() => {});
    assert.deepEqual(sent, [["http://localhost/new", "new"]]);
    assert.equal(xhr.listeners.size, 0);
});
