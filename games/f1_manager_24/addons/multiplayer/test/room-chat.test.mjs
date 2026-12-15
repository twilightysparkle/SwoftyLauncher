import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const source = fs.readFileSync(path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer/main.js"), "utf8");

function addon() {
    let factory = null;
    vm.runInNewContext(source, { define: (_deps, f) => { factory = f; }, Promise, setTimeout, clearTimeout });
    return factory();
}

const { chatUpdate, chatAgo } = addon();
const plain = (x) => JSON.parse(JSON.stringify(x));
const line = (n) => ({ id: "c_" + String(n).padStart(4, "0"), name: "A", body: "line " + n, at: 1000 });
const lines = (from, to) => Array.from({ length: to - from + 1 }, (_, i) => line(from + i));

test("the page shows the newest 20 lines", () => {
    const next = chatUpdate({ lines: [], unread: 0 }, { lines: lines(1, 50) }, false);
    assert.equal(next.lines.length, 20);
    assert.equal(next.lines[0].id, "c_0031");
    assert.equal(next.unread, 0);
});

test("lines that arrive while the player scrolls up count as unread until they are back at the end", () => {
    const first = chatUpdate({ lines: [], unread: 0 }, { lines: lines(1, 3) }, true);
    assert.equal(first.unread, 0, "the first lines are not new");
    const second = chatUpdate(first, { lines: lines(1, 5) }, true);
    assert.equal(second.unread, 2);
    const third = chatUpdate(second, { lines: lines(1, 6) }, true);
    assert.equal(third.unread, 3);
    assert.equal(chatUpdate(third, { lines: lines(1, 7) }, false).unread, 0);
    assert.equal(chatUpdate(third, { lines: lines(1, 6) }, true).unread, 3, "nothing new keeps the count");
});

test("a missing or odd answer leaves no lines", () => {
    assert.deepEqual(plain(chatUpdate({ lines: [], unread: 0 }, null, false)), { lines: [], unread: 0 });
    assert.deepEqual(plain(chatUpdate({ lines: [], unread: 0 }, { lines: "x" }, false)), { lines: [], unread: 0 });
});

test("a line's age reads in words", () => {
    assert.equal(chatAgo(1000, 20000), "just now");
    assert.equal(chatAgo(0, 20000), "");
    assert.equal(chatAgo(1000, 1000 + 5 * 60000), "5 min ago");
    assert.equal(chatAgo(1000, 1000 + 3 * 3600000), "3 h ago");
});

const { chatBody, chatSend } = addon();

test("the send posts the line to /chat", async () => {
    const posts = [];
    const r = await chatSend((p, b) => { posts.push([p, b]); return Promise.resolve({}); }, "  box   box\n");
    assert.deepEqual(plain(posts), [["/chat", { body: "box box" }]]);
    assert.deepEqual(plain(r), { clear: true, error: null });
});

test("a line is capped at 300 characters", async () => {
    assert.equal(chatBody("x".repeat(500)).length, 300);
    const posts = [];
    await chatSend((p, b) => { posts.push(b); return Promise.resolve({}); }, "y".repeat(400));
    assert.equal(posts[0].body.length, 300);
});

test("the field clears on an accepted line and keeps the text when the launcher refuses it", async () => {
    const no = await chatSend(() => Promise.reject(new Error("You are muted.")), "hi");
    assert.deepEqual(plain(no), { clear: false, error: "You are muted." });
    const posts = [];
    const empty = await chatSend((p, b) => { posts.push(b); return Promise.resolve({}); }, "   ");
    assert.deepEqual(plain(empty), { clear: false, error: null });
    assert.equal(posts.length, 0, "an empty line is not sent");
});

const { chatPollMs, chatEscapeGuard } = addon();

test("the page asks again quickly until the launcher has read the room, then at the slow pace", () => {
    assert.equal(chatPollMs({ loaded: false, ready: false }), 500);
    assert.equal(chatPollMs({ loaded: true, ready: false }), 500);
    assert.equal(chatPollMs({ loaded: true, ready: true }), 2000);
    assert.equal(chatPollMs({ loaded: true }), 2000, "an older launcher that never says ready");
});

test("Escape in the send field keeps the game's Cancel away, while typing and just after", () => {
    let t = 1000;
    const g = chatEscapeGuard(() => t);
    assert.equal(g.blocks(true, false), false, "Cancel outside the field is the game's");
    assert.equal(g.blocks(false, true), false, "other buttons are never blocked");
    assert.equal(g.blocks(true, true), true, "Cancel while the field has the focus");
    g.escape();
    t += 100;
    assert.equal(g.blocks(true, false), true, "the Cancel that follows the Escape key");
    t += 600;
    assert.equal(g.blocks(true, false), false, "the hold ends");
});
