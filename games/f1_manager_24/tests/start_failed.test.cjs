"use strict";
const test = require("node:test");
const assert = require("node:assert");
const fs = require("node:fs");
const path = require("node:path");

const CAREER = path.join(__dirname, "..", "core", "std", "career.js");
const QUIET = path.join(__dirname, "..", "core", "lib", "quiet.js");

function define(file, lookup) {
    let deps = null;
    let factory = null;
    new Function("define", fs.readFileSync(file, "utf8"))((d, f) => { deps = d; factory = f; });
    const exports = {};
    factory.apply(null, deps.map((d) => (d === "exports" ? exports : d === "require" ? () => ({}) : lookup[d])));
    return exports;
}

function load(opts) {
    const lines = [];
    const requests = [];
    const sent = [];
    const log = {
        core: { info: (m) => lines.push(m), warn: (...a) => lines.push("WARN " + a.join(" ")), error: (...a) => lines.push("ERROR " + a.join(" ")), debug() {} },
        flush: () => Promise.resolve(),
    };
    const answers = Object.assign({ start: { status: 200, json: { ok: true, slot: "save2" } }, of: { status: 200, json: { career: "a/2023", year: 2023 } }, discard: { status: 200, json: { ok: true, slot: "save1", backup: "/b/1-save1.sav" } } }, opts && opts.answers);
    let pending = null;
    const http = {
        stats: () => ({ waiting: 0, active: 0 }),
        failure: (r) => Object.assign(new Error("HTTP " + r.status + (r.json && r.json.error ? ": " + r.json.error : "")), { status: r.status }),
        request: (method, url, body) => {
            const route = url.split("?")[0].replace(/^.*\//, "");
            requests.push({ method, route, body: body ? JSON.parse(body) : null });
            if (route === "pending" && method === "POST" && opts && opts.pendingPosts && opts.pendingPosts.length) {
                const status = opts.pendingPosts.shift();
                if (status !== 200)
                    return Promise.resolve({ status, json: null });
            }
            if (route === "pending" && method === "POST") {
                pending = JSON.parse(body);
                return Promise.resolve({ status: 200, json: pending });
            }
            if (route === "pending")
                return Promise.resolve({ status: 200, json: pending && pending.career ? pending : null });
            const a = answers[route];
            return Promise.resolve(typeof a === "function" ? a() : a);
        },
    };
    const M = { Engine: { sendEvent: (n, a) => sent.push(a === undefined ? n : n + ":" + a) } };
    const game = { loadAll: () => Promise.resolve({ "common/core/Engine": M.Engine }) };
    const quiet = define(QUIET, { "./log": log });
    const career = define(CAREER, { "../lib/log": log, "../lib/quiet": quiet, "../lib/http": http, "../lib/game": game, "../lib/data": { get: () => undefined, getMany: () => ({}), children: () => [] } });
    career.setup({ bridge: { career: "http://127.0.0.1:1/career" }, careers: [{ id: "a/2023", addon: "a", key: "a/2023", name: "2023", year: 2023 }], records: {} }, { emit() {} });
    const ui = { overlays: [], notices: [], blocked: [] };
    const hooks = { overlay: (s) => ui.overlays.push(s), notice: (n) => ui.notices.push(n), blocked: (...a) => ui.blocked.push(a) };
    career.registerUi(hooks);
    career.setCalls({ quitToMenu: () => Promise.resolve() });
    return { career, ui, lines, requests, sent, getPending: () => pending };
}

const FAIL = { status: 500, json: { ok: false, error: "F1 Manager 2024 isn't installed here" } };

test("a failed /start shows a notice with the reason, no modal, and keeps the saved stage", async () => {
    const t = load({ answers: { start: FAIL } });
    const type = t.career.find("a/2023");
    await assert.rejects(t.career.runStart(type, { team: 3, slot: "save2", from: 1 }), /isn't installed here/);
    assert.strictEqual(t.ui.notices.length, 1);
    assert.match(t.ui.notices[0].reason, /isn't installed here/);
    assert.strictEqual(t.ui.notices[0].year, 2023);
    assert.deepStrictEqual(t.ui.blocked, [], "no modal");
    assert.ok(!t.ui.overlays.some((o) => o && o.error), "the blocking build overlay never shows the error");
    assert.strictEqual(t.getPending().stage, "start", "the stage stays saved");
    assert.strictEqual(t.getPending().career, "a/2023");
    assert.deepStrictEqual(t.sent, [], "nothing is sent to the game");
    assert.ok(!t.requests.some((r) => r.route === "discard"), "nothing is removed by itself");
});

test("Retry runs /start again and finishes the career start when it works", async () => {
    let n = 0;
    const t = load({ answers: { start: () => (++n === 1 ? FAIL : { status: 200, json: { ok: true, slot: "save2" } }) } });
    const type = t.career.find("a/2023");
    await assert.rejects(t.career.runStart(type, { team: 3, slot: "save2", from: 1 }));
    await t.career.retryStart();
    assert.strictEqual(t.requests.filter((r) => r.route === "start").length, 2);
    assert.deepStrictEqual(t.ui.notices[t.ui.notices.length - 1], null, "the notice is cleared");
    assert.deepStrictEqual(t.sent, ["LoadGame:save2"], "then the rewritten save loads");
    assert.deepStrictEqual(t.getPending(), { career: null, team: null, slot: null, stage: null, since: null, why: null });
});

test("Resume the stage continues from the stage the bridge holds", async () => {
    let n = 0;
    const t = load({ answers: { start: () => (++n === 1 ? FAIL : { status: 200, json: { ok: true, slot: "save2" } }) } });
    const type = t.career.find("a/2023");
    await assert.rejects(t.career.runStart(type, { team: 3, slot: "save2", from: 1 }));
    await t.career.resumeStage();
    assert.strictEqual(t.requests.filter((r) => r.route === "start").length, 2);
    assert.deepStrictEqual(t.sent, ["LoadGame:save2"]);
    const body = t.requests.filter((r) => r.route === "start")[1].body;
    assert.deepStrictEqual(body, { career: "a/2023", slot: "save2" });
});

test("Remove asks the launcher to discard the stock slot, which backs it up, and says what it did", async () => {
    const t = load({ answers: { start: FAIL } });
    const type = t.career.find("a/2023");
    await assert.rejects(t.career.runStart(type, { team: 3, slot: "save1", from: 1 }));
    const r = await t.career.discardStock();
    assert.deepStrictEqual(r, { ok: true, slot: "save1", backup: "/b/1-save1.sav" });
    const d = t.requests.find((q) => q.route === "discard");
    assert.deepStrictEqual(d.body, { slot: "save1" });
    assert.strictEqual(t.getPending().career, null, "the saved stage is cleared once the slot is gone");
    assert.match(t.lines.join("\n"), /removed the stock save save1 after a backup at \/b\/1-save1.sav/);
});

test("a failed removal throws and leaves the saved stage so the player can still retry", async () => {
    const t = load({ answers: { start: FAIL, discard: { status: 500, json: { ok: false, error: "no save save1" } } } });
    const type = t.career.find("a/2023");
    await assert.rejects(t.career.runStart(type, { team: 3, slot: "save1", from: 1 }));
    await assert.rejects(t.career.discardStock(), /no save save1/);
    assert.strictEqual(t.getPending().stage, "start");
});

test("Dismiss clears the saved stage, the failure and the pending type so the next launch does not run the start again", async () => {
    const t = load({ answers: { start: FAIL } });
    const type = t.career.find("a/2023");
    await assert.rejects(t.career.runStart(type, { team: 3, slot: "save2", from: 1 }));
    assert.strictEqual(t.getPending().stage, "start");
    assert.ok(t.career.isPending());
    await t.career.abandonStart();
    assert.strictEqual(t.getPending().stage, null, "the stage is gone");
    assert.ok(!t.career.isPending());
    assert.strictEqual(t.career.current().stock, true);
    assert.deepStrictEqual(t.ui.notices[t.ui.notices.length - 1], null, "the notice is cleared");
    assert.ok(!t.requests.some((r) => r.route === "discard"), "no save is touched");
    await assert.rejects(t.career.retryStart(), /no failed start to retry/);
});

test("Retry and Resume refuse cleanly when nothing is left to run, so the picker can offer Dismiss again", async () => {
    const t = load({ answers: { start: FAIL } });
    await assert.rejects(t.career.retryStart(), /no failed start to retry/);
    await assert.rejects(t.career.resumeStage(), /no saved stage to resume/);
    assert.deepStrictEqual(t.ui.notices, [], "neither touches the notice before it can run");
});

test("a failure in another step still uses the blocking overlay, unchanged", async () => {
    const t = load();
    t.career.setCalls({ quitToMenu: () => Promise.reject(new Error("menu never came back")) });
    const type = t.career.find("a/2023");
    await assert.rejects(t.career.runStart(type, { team: 3, slot: null }), /menu never came back/);
    assert.strictEqual(t.ui.notices.length, 0);
    assert.ok(t.ui.overlays.some((o) => o && o.error === "menu never came back"));
});

test("the save the launcher names is the one that loads, never ContinueGame", async () => {
    const t = load({ answers: { start: { status: 200, json: { ok: true, slot: "save7" } }, of: { status: 200, json: { career: "a/2023", year: 2023 } } } });
    await t.career.runStart(t.career.find("a/2023"), { team: 3, slot: "save7", from: 1 });
    assert.deepStrictEqual(t.sent, ["LoadGame:save7"]);
    assert.ok(!t.sent.includes("ContinueGame"));
    const of = t.requests.find((r) => r.route === "of");
    assert.ok(of, "the rewritten save is read back through /of");
});

test("a save that does not read back as the season shows the could-not-be-applied notice and loads nothing", async () => {
    const t = load({ answers: { of: { status: 200, json: { career: "stock", year: 2024 } } } });
    await assert.rejects(t.career.runStart(t.career.find("a/2023"), { team: 3, slot: "save2", from: 1 }), /stock career, not the 2023 season/);
    assert.strictEqual(t.ui.notices.length, 1);
    assert.strictEqual(t.ui.notices[0].title, "The season could not be applied to this career");
    assert.match(t.ui.notices[0].reason, /save save2 is a stock career/);
    assert.deepStrictEqual(t.sent, [], "nothing is loaded");
    assert.deepStrictEqual(t.ui.blocked, [], "no modal");
    assert.strictEqual(t.getPending().stage, "start", "the stage stays saved for Resume");
    assert.ok(!t.requests.some((r) => r.route === "discard"));
});

test("a wrong year, an unreadable save and a reply without a slot all stop the flow with the notice", async () => {
    for (const answers of [
        { of: { status: 200, json: { career: "a/2023", year: 2024 } } },
        { of: { status: 404, json: { ok: false, error: "no save" } } },
        { start: { status: 200, json: { ok: true } } },
    ]) {
        const t = load({ answers });
        await assert.rejects(t.career.runStart(t.career.find("a/2023"), { team: 3, slot: "save2", from: 1 }));
        assert.strictEqual(t.ui.notices.length, 1);
        assert.strictEqual(t.ui.notices[0].title, "The season could not be applied to this career");
        assert.deepStrictEqual(t.sent, []);
    }
});

test("a flow with no slot never asks /start to pick one, it stops with the could-not-find notice", async () => {
    const t = load();
    await assert.rejects(t.career.runStart(t.career.find("a/2023"), { team: 3, slot: null, from: 1 }), /your saves are untouched, try again/);
    assert.ok(!t.requests.some((r) => r.route === "start"), "/start is not reached with a null slot");
    assert.strictEqual(t.ui.notices[0].title, "Couldn't find the saved career");
    assert.deepStrictEqual(t.sent, []);
});

test("since is sent to /start and a slot_older_than_request refusal reads as could-not-be-applied", async () => {
    const t = load({ answers: { start: { status: 400, json: { ok: false, code: "slot_older_than_request", error: "older", slot: "save3", mtime: 5 } } } });
    await assert.rejects(t.career.runStart(t.career.find("a/2023"), { team: 3, slot: "save3", since: 1234, from: 1 }));
    const body = t.requests.find((r) => r.route === "start").body;
    assert.strictEqual(body.since, 1234);
    assert.strictEqual(t.ui.notices[0].title, "The season could not be applied to this career");
    assert.match(t.ui.notices[0].reason, /looks older than the one just created/);
    assert.match(t.ui.notices[0].reason, /save3/);
    assert.deepStrictEqual(t.sent, []);
});

async function tick(mock, ms) {
    for (let t = 0; t < ms; t += 500) {
        mock.timers.tick(500);
        for (let i = 0; i < 20; i++)
            await Promise.resolve();
    }
}

test("a created career never gets the error overlay back over the hub when the page outlives the 120 s wait", async (c) => {
    c.mock.timers.enable({ apis: ["setTimeout", "Date"] });
    const t = load({});
    const type = t.career.find("a/2023");
    t.career.newCareer({ type, team: 3 }).catch(() => {});
    await tick(c.mock, 1000);
    assert.ok(t.sent.includes("NewCareer"), "NewCareer was sent");
    t.career.resumeCreated();
    await tick(c.mock, 130000);
    assert.ok(!t.ui.overlays.some((o) => o && o.error), "no error overlay, ever");
    assert.strictEqual(t.ui.overlays[t.ui.overlays.length - 1], null, "the last overlay call hides it");
    assert.ok(!t.lines.some((l) => /did not switch/.test(l)));
});

test("a flow that ends clears the 120 s wait, so no error overlay comes 120 s later", async (c) => {
    c.mock.timers.enable({ apis: ["setTimeout", "Date"] });
    const t = load({});
    const type = t.career.find("a/2023");
    t.career.newCareer({ type, team: 3 }).catch(() => {});
    await tick(c.mock, 1000);
    await t.career.runStart(type, { team: 3, slot: "save2", from: 1 }).catch(() => {});
    await tick(c.mock, 130000);
    assert.ok(!t.ui.overlays.some((o) => o && o.error), "no error overlay after the flow ended");
});

test("an error overlay is refused once the hub is reached and no flow runs", async () => {
    const t = load({});
    t.career.resumeCreated();
    await Promise.resolve();
    const before = t.ui.overlays.length;
    assert.ok(t.ui.overlays[before - 1] === null);
    assert.ok(!t.ui.overlays.some((o) => o && o.error));
});

test("a new career asks the bridge again when the first answers are 404 and goes on once it answers", async () => {
    const t = load({ pendingPosts: [404, 404, 200] });
    await t.career.beginCreate(t.career.find("a/2023"), 3);
    assert.strictEqual(t.requests.filter((r) => r.method === "POST" && r.route === "pending").length, 3);
    assert.strictEqual(t.getPending().stage, "created");
});

test("a new career names the address and what to do when the bridge never answers", async () => {
    const t = load({ pendingPosts: [404, 404, 404] });
    await assert.rejects(t.career.beginCreate(t.career.find("a/2023"), 3), (e) => {
        assert.match(e.message, /did not answer at 127\.0\.0\.1:1 \(404\)/);
        assert.match(e.message, /Keep Swofty Launcher open/);
        return true;
    });
    assert.strictEqual(t.requests.filter((r) => r.method === "POST" && r.route === "pending").length, 3);
});

test("a stage the game saves keeps the since of the start so the launcher can finish it when the game closes", async () => {
    const t = load();
    await t.career.runStart(t.career.find("a/2023"), { team: 3, slot: "save3", since: 1234, from: 1, born: true });
    const puts = t.requests.filter((r) => r.method === "POST" && r.route === "pending" && (r.body.stage === "born-start" || r.body.stage === "born-load"));
    assert.strictEqual(puts.length, 2);
    for (const p of puts)
        assert.strictEqual(p.body.since, 1234, p.body.stage);
});

test("a start_failed refusal is shown in the launcher's words, without the HTTP status", async () => {
    const error = "Close the game, move them out of its Paks folders, press Play again, then start a new career";
    const t = load({ answers: { start: { status: 500, json: { ok: false, code: "start_failed", error, detail: "4 foreign key violations" } } } });
    await assert.rejects(t.career.runStart(t.career.find("a/2023"), { team: 3, slot: "save2", from: 1 }));
    assert.strictEqual(t.ui.notices[0].reason, error + ".");
});
