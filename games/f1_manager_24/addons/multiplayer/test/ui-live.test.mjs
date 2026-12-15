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

const { isEscape, createToasts, dayLabel, playerState, chatEscapeGuard, notLiveLine } = addon();

test("only the Escape key counts as Escape in the chat field", () => {
    assert.equal(isEscape({ keyCode: 27 }), true);
    assert.equal(isEscape({ key: "Escape" }), true);
    assert.equal(isEscape({ keyCode: 13 }), false);
    assert.equal(isEscape({ key: "Enter" }), false);
    assert.equal(isEscape(null), false);
});

test("a day reads as day month year", () => {
    assert.equal(dayLabel("2026-12-15"), "15 Dec 2026");
    assert.equal(dayLabel("2027-01-03"), "3 Jan 2027");
    assert.equal(dayLabel("soon"), "soon");
});

test("a player's state: away, blocked, syncing, ready, working", () => {
    assert.equal(playerState({ day: null }, { connected: false }).text, "AWAY");
    assert.equal(playerState({ day: null }, { connected: true, blocked: "no track" }).text, "BLOCKED");
    assert.equal(playerState({ day: { advancing: true } }, { connected: true, ready: true }).text, "SYNCING");
    assert.equal(playerState({ day: { advancing: false } }, { connected: true, ready: true }).text, "READY");
    assert.equal(playerState({ day: { advancing: false } }, { connected: true, ready: false }).text, "WORKING");
});

test("toasts: kinds, default ttl, sticky ttl 0, dismiss, actions, and at most four kept", () => {
    let t = 1000;
    {
        const api = createToasts(() => t);
        const id = api.show({ kind: "fia", body: "Track limits, car 4" });
        api.show({ kind: "offer", body: "Loan a reserve driver?", ttl_ms: 0, id: "offer-1" });
        assert.equal(api.list().length, 2);
        t += 6500;
        const left = api.list();
        assert.equal(left.length, 1, "the default ttl is 6 s");
        assert.equal(left[0].id, "offer-1", "ttl 0 stays until dismissed");
        api.dismiss("offer-1");
        assert.equal(api.list().length, 0);
        assert.equal(typeof id, "string");
        for (let i = 0; i < 6; i++) api.show({ body: "n" + i, ttl_ms: 0 });
        assert.equal(api.list().length, 4, "at most four toasts are kept");
        api.show({ kind: "nope", body: "x", ttl_ms: 0 });
        assert.equal(api.list().at(-1).kind, "info", "an unknown kind is a notice");
        api.show({ actions: [{ id: "a", label: "one" }, { id: "b", label: "two" }, { id: "c", label: "three" }], ttl_ms: 0, id: "act" });
        assert.equal(api.list().find((x) => x.id === "act").actions.length, 2, "at most two actions");
    }
});

test("actions reach every listener with the toast id and action id, then the toast goes", () => {
    const api = createToasts(() => 0);
    const seen = [];
    const off = api.onAction((id, action) => seen.push([id, action]));
    api.onAction(() => { throw new Error("a broken listener"); });
    api.show({ id: "x1", kind: "chat", ttl_ms: 0, actions: [{ id: "reply", label: "reply" }] });
    api.act("x1", "reply");
    assert.deepEqual(seen, [["x1", "reply"]]);
    assert.equal(api.list().length, 0);
    off();
    api.show({ id: "x2", ttl_ms: 0 });
    api.act("x2", "none");
    assert.deepEqual(seen, [["x1", "reply"]], "an unsubscribed listener is not called");
});

test("Escape in the field is refused while it has the focus, and the hold covers the game's Cancel", () => {
    let t = 0;
    const g = chatEscapeGuard(() => t);
    assert.equal(g.blocks(true, true), true);
    g.escape();
    t += 300;
    assert.equal(g.blocks(true, false), true);
    t += 1000;
    assert.equal(g.blocks(true, false), false);
});

test("a room that isn't live yet says who it waits for and why", () => {
    const members = [{ id: "h", host: true }, { id: "m", host: false }];
    const why = "the host's game hasn't started the room's live session yet";
    const member = notLiveLine({ me: "m", members, not_live: why });
    assert.match(member, /^Waiting for the host's game to play the room live \(the host's game hasn't started/);
    assert.match(member, /Continue waits/);
    const host = notLiveLine({ me: "h", members, not_live: "the room has no key yet" });
    assert.equal(host, "Your game isn't playing the room live yet (the room has no key yet). Close the game and press Play on the room page.");
});
