"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

test("serialize loopback requests without a trailing slash", () => {
    const api = {};
    const file = path.join(__dirname, "../core/lib/http.js");
    new Function("define", fs.readFileSync(file, "utf8"))(
        (_, factory) => factory(null, api, {})
    );

    for (const url of ["http://127.0.0.1:1234", "http://localhost?q", "ws://LOCALHOST:80#x", "https://localhost/"])
        assert.equal(api.isLoopback(url), true, url);
    for (const url of ["http://localhost.example/", "http://127.0.0.12", "http://localhost:9x/"])
        assert.equal(api.isLoopback(url), false, url);
});
