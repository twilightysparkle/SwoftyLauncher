import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const source = fs.readFileSync(path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer/deals.js"), "utf8");

function deals() {
    let factory = null;
    vm.runInNewContext(source, { define: (_deps, f) => { factory = f; } });
    return factory();
}

const d = deals();
const plain = (x) => JSON.parse(JSON.stringify(x));

function offer(id, extra) {
    return { topic: "deals.offer", from_seat: "a", at: 1, body: Object.assign({
        id, kind: "loan", from: "a", to: "b", by: "a", status: "offered", note: "", revision: 1,
    }, extra || {}) };
}

test("an open offer is shown to the other side only", () => {
    assert.equal(d.incoming([offer(1)], "b").length, 1);
    assert.equal(d.incoming([offer(1)], "a").length, 0);
    assert.equal(d.incoming([offer(1)], "z").length, 0);
});

test("a deal that was answered, agreed or applied drops off the offers", () => {
    const answered = [offer(1), { topic: "deals.accept", at: 2, body: { id: 1, status: "ready", from: "a", to: "b", by: "a" } }];
    assert.equal(d.incoming(answered, "b").length, 0);
    const counter = [offer(1), offer(1, { by: "b", status: "offered" })];
    assert.equal(d.incoming(counter, "a").length, 1, "the counter is an offer to the first side");
    assert.equal(d.incoming(counter, "b").length, 0, "the counterer waits for the answer");
});

test("answers go out as the host's topics with the deal id", () => {
    assert.deepEqual(plain(d.answer("accept", 4)), { topic: "deals.accept", body: { id: 4 } });
    assert.deepEqual(plain(d.answer("decline", 4)), { topic: "deals.decline", body: { id: 4 } });
    assert.equal(d.answer("counter", 4), null);
});

test("a new offer is announced once as an offer toast with two actions, and a gone one is dismissed", () => {
    const shown = [];
    const dismissed = [];
    let onAction = null;
    const sent = [];
    const offers = d.createOffers({
        notify: {
            show: (n) => { shown.push(n); return n.id; },
            dismiss: (id) => { dismissed.push(id); },
            onAction: (fn) => { onAction = fn; return () => {}; },
        },
        send: (m) => sent.push(m),
    });
    const items = d.incoming([offer(9, { note: "Hamilton for a race" })], "b");
    offers.sync(items);
    offers.sync(items);
    assert.equal(shown.length, 1);
    assert.equal(shown[0].id, "deal-9");
    assert.equal(shown[0].kind, "offer");
    assert.equal(shown[0].ttl_ms, 0);
    assert.deepEqual(plain(shown[0].actions.map((a) => a.id)), ["accept", "decline"]);
    offers.sync([]);
    assert.deepEqual(dismissed, ["deal-9"]);
    onAction("deal-9", "accept");
    assert.deepEqual(plain(sent), [{ topic: "deals.accept", body: { id: 9 } }]);
    assert.deepEqual(dismissed, ["deal-9", "deal-9"]);
});

test("the panel renders nothing without offers and two buttons for each offer", () => {
    const h = (tag, props, ...kids) => ({ tag, props, kids: kids.flat() });
    const button = (hh, label) => ({ label });
    assert.equal(d.panel(h, button, [], () => {}), null);
    const out = d.panel(h, button, [{ id: 3, kind: "swap", note: "" }], () => {});
    assert.equal(out.kids.length, 1);
    const row = out.kids[0].kids.find((k) => k && k.props && k.props.className === "f1m-mp-row");
    assert.deepEqual(row.kids.map((b) => b.label), ["ACCEPT", "DECLINE"]);
});

test("an expired offer is named once to each side, never to a bystander", () => {
    const expired = { topic: "deals.expired", at: 9, body: { id: 1, kind: "loan", from: "a", to: "b", by: "a", status: "expired" } };
    assert.equal(d.expiries([offer(1), expired], "a").length, 1);
    assert.equal(d.expiries([offer(1), expired, expired], "b").length, 1);
    assert.equal(d.expiries([expired], "z").length, 0);
    assert.equal(d.incoming([offer(1), expired], "b").length, 0, "an expired offer is no longer offered");
});

test("the proposer sees its offer as sent and both sides see an agreed deal", () => {
    const names = { jo: "Jo", ari: "Ari" };
    const sent = d.progress([offer(1, { by: "jo", from: "jo", to: "ari" })], "jo", names);
    assert.equal(sent.length, 1);
    assert.equal(sent[0].title, "Offer sent");
    assert.equal(sent[0].body, "Waiting for Ari to answer: Driver loan");
    assert.equal(d.progress([offer(1, { by: "jo", from: "jo", to: "ari" })], "ari", names).length, 0, "the receiver is asked, not told");
    const agreed = [offer(1, { by: "jo", from: "jo", to: "ari" }), { topic: "deals.agreed", at: 2, body: { id: 1, kind: "loan", from: "jo", to: "ari", by: "jo", status: "ready" } }];
    assert.equal(d.progress(agreed, "ari", names)[0].body, "Driver loan with Jo, waiting for the host to apply it");
    assert.equal(d.progress(agreed, "jo", names)[0].body, "Driver loan with Ari, waiting for the host to apply it");
    assert.equal(d.progress([offer(1, { by: "jo", from: "jo", to: "ari" })], "z", names).length, 0);
});
