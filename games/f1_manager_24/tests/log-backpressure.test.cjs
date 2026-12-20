"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

test("bound pending launcher logs while the sink is stalled", async () => {
    const sent = [];
    const http = { request: async (_, url, body) => { sent.push(body); } };
    const api = {};
    const file = path.join(__dirname, "../core/lib/log.js");
    new Function("define", "console", fs.readFileSync(file, "utf8"))(
        (_, factory) => factory(null, api, http), { log() {} }
    );

    api.setSink("http://localhost/log");
    for (let i = 0; i < 700; ++i)
        api.core.info("line " + i);
    await api.flush();
    const lines = sent[0].trim().split("\n");
    assert.equal(lines.length, api.lines().length);
    assert.match(lines[0], /line 200$/);
    assert.match(lines.at(-1), /line 699$/);
});
