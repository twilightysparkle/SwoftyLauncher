"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

test("yield between refused log flushes so the HTTP queue can drain", async () => {
    let attempts = 0;
    let yielded = false;
    const http = {
        async request() {
            if (++attempts === 1) {
                setTimeout(() => { yielded = true; }, 0);
                throw { dropped: true };
            }
        },
    };
    const api = {};
    const file = path.join(__dirname, "../core/lib/log.js");
    new Function("define", "console", fs.readFileSync(file, "utf8"))(
        (_, factory) => factory(null, api, http), { log() {} }
    );

    api.setSink("http://localhost/log");
    api.core.info("test");
    const flushed = api.flush();
    await flushed;
    assert.equal(attempts, 2);
    assert.equal(yielded, true);
});
