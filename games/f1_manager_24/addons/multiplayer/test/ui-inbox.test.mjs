import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";
import { Note } from "./note-module.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const read = (name) => fs.readFileSync(path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer/mp", name), "utf8");
const source = read("inbox.js");
const plain = (x) => JSON.parse(JSON.stringify(x));
const settle = async () => { for (let i = 0; i < 20; i++) await Promise.resolve(); };

function amd(text, deps, globals = {}) {
    let factory = null;
    vm.runInNewContext(text, { define: (_deps, f) => { factory = f; }, Promise, Date, Symbol, console, ...globals });
    return factory(...deps);
}

const Teams = amd(read("teams.js"), []);
const RealNative = amd(read("native.js"), []);
const kitFor = (std, log) => ({ h: (...a) => std.h(...a), use: () => { log.kit = "in"; return () => { log.kit = "out"; }; }, model: { gameText: (x) => "literal " + x } });
const m = amd(source, [{}, RealNative, Teams, Note]).model;
const room = (members, extra) => ({ room: { code: "R", team_names: { 2: "McLaren", 4: "Mercedes" } }, live: Object.assign({ me: "me", members }, extra) });
const jo = (extra) => Object.assign({ id: "jo", name: "Jo", team: null, connected: true }, extra);
const nameOf = (t) => ({ 2: "McLaren", 4: "Mercedes" })[t];
const told = (before, after, hub = true) => plain(m.happened(room(before), room(after), nameOf, hub).map((e) => [m.noteTitle(e), m.noteText(e)]));

test("each kind of notice has one place, and what other screens already tell has none", () => {
    const at = (kind, live, hub = true) => m.fromNotice({ id: 1, kind, text: "Something happened.", at: 5 }, { live }, hub)?.place ?? null;
    for (const kind of ["member", "something_new", "constructor", "deadline", "order_refused", "signing"]) assert.equal(at(kind), "note", kind);
    for (const kind of ["host_edit", "career"]) assert.equal(at(kind), "mail", kind);
    for (const kind of ["deal", "race_control", "blocked"]) assert.equal(at(kind), null, kind);
    assert.equal(at("order_refused", {}, false), null, "the orders line says it");
    assert.equal(at("host", { host_left: true }), null);
    assert.equal(at("host", { host_left: false }), "note");
    assert.equal(at("paused", { paused: { member: "jo" } }), null);
    assert.equal(at("parts", { race: { gate: {} } }), null);
    assert.equal(m.fromNotice({ id: 1, kind: "deadline", text: "x".repeat(200), at: 5 }, {}, true).place, "mail", "a toast has no room for it");
});

test("the old offer messages are left to deals, with or without buttons", async () => {
    const w = world("TeamManagement");
    const stop = w.lane.mount(w.std, w.store);
    await settle();
    w.lane.notify.show({ kind: "offer", title: "Offer", body: "Jo offers a driver." });
    w.lane.notify.show({ id: "deal-1", kind: "offer", title: "Offer", actions: [{ id: "accept", label: "Accept" }] });
    w.run(9000);
    assert.equal(w.log.toasts.length, 0);
    assert.equal(w.log.wraps.InboxNavTab.render({ attributes: {} }, { state: {} }).attributes.showNotification, undefined);
    w.lane.notify.show({ kind: "warn", title: "Only a title" });
    w.run(9000);
    assert.deepEqual(w.log.toasts.map((t) => t[0]), ["Only a title"]);
    stop();
});

test("a name the game's toast has no letters for is left out, every other name stays", () => {
    const say = (e) => plain(m.toastOf(e));
    for (const name of ["P\u00e9rez", "Pe\u0301rez", "\u00c7a\u011flar", "\u0141ukasz", "H\u00fclkenberg \u2013 1"])
        assert.deepEqual(say({ who: [name], verb: "joined the room" }), { title: name.normalize("NFC") + " joined the room", text: "" });
    for (const name of ["\u0418\u0432\u0430\u043d", "\u3086\u304d", "Jo\ud83c\udfce", "\u0108"])
        assert.deepEqual(say({ who: ["Alex", name], verb: "joined the room" }), { title: "New room message", text: "" });
    assert.deepEqual(say({ title: "McLaren is free", text: "\u0418\u0432\u0430\u043d left the room." }), { title: "McLaren is free", text: "" });
    assert.deepEqual(say({ title: "The room", text: "\u0418\u0432\u0430\u043d is back." }), { title: "New room message", text: "" });
});

test("a mail about the career comes from the host", () => {
    const e = m.fromNotice({ id: 1, kind: "host_edit", text: "Budget raised.", at: 5 }, room([jo({ host: true, team: 4 })]), true);
    assert.deepEqual([e.from, e.team], ["Jo", 4]);
});

test("joins, leaves and connections are told in the hub, never about yourself", () => {
    assert.deepEqual(told([], [jo()]), [["Jo joined the room", ""]]);
    assert.deepEqual(told([jo()], []), [["Jo left the room", ""]]);
    assert.deepEqual(told([jo()], [jo({ connected: false })]), [["Jo lost the connection", ""]]);
    assert.deepEqual(told([], [jo()], false), [], "the race banner tells it");
    assert.deepEqual(told([], [{ id: "me", name: "Me", team: 2 }]), []);
    assert.deepEqual(told([jo({ host: true })], [jo({ host: true, connected: false })]), []);
    assert.equal(m.happened(room([jo()]), { room: null, live: null }, nameOf, true).length, 0, "a lost room is not everyone leaving");
});

test("a team change is one toast in teams' words, with no second message for who came or went with it", () => {
    assert.deepEqual(told([jo()], [jo({ team: 2 })]), [["Jo runs McLaren", ""]]);
    assert.deepEqual(told([], [jo({ team: 2 })]), [["Jo runs McLaren", ""]]);
    assert.deepEqual(told([jo({ team: 2 })], []), [["McLaren is free", "Jo left the room."]]);
    assert.deepEqual(told([jo({ team: 2 })], [jo({ team: 4 })]), [["Jo runs Mercedes", "Jo ran McLaren before. That team is free now."]]);
    assert.deepEqual(told([jo({ team: 2 })], [{ id: "ari", name: "Ari", team: 2, connected: true }]), [["Ari runs McLaren", "Jo ran it before."]]);
    assert.equal(told([jo()], [jo({ team: 2 })], false).length, 1, "in the race weekend too");
});

test("a burst becomes one toast, and someone who drops and is back says nothing", () => {
    const q = m.createQueue();
    m.changes(room([]), room([jo(), { id: "ari", name: "Ari", connected: true }])).forEach((e) => q.add(e, 1000));
    assert.deepEqual(plain(q.next(1000)), { wait: 1200 });
    assert.equal(m.noteTitle(q.next(2200).event), "Jo and Ari joined the room");
    assert.equal(q.next(2200), null);
    m.changes(room([jo()]), room([jo({ connected: false })])).forEach((e) => q.add(e, 3000));
    m.changes(room([jo({ connected: false })]), room([jo()])).forEach((e) => q.add(e, 3500));
    assert.equal(q.next(9000), null);
});

test("a burst of one kind shows the last and counts the rest, quiet ones wait and go first when it is too much", () => {
    const q = m.createQueue();
    q.add({ group: "info", title: "The room", text: "quiet", quiet: true }, 0);
    ["a", "b", "b", "c"].forEach((text, i) => q.add({ group: "order_refused", title: "Order refused", text }, i));
    assert.equal(m.noteText(q.next(5000).event), "c And 2 more.");
    assert.equal(q.next(5000).event.text, "quiet");
    for (let t = 0; t <= 3000; t += 500) q.add({ group: "g", title: "T", text: "t" + t }, t);
    assert.ok(q.next(3000).event, "it does not wait for ever");
    q.add({ group: "low", title: "T", text: "low", quiet: true }, 0);
    for (let i = 0; i < 8; i++) q.add({ group: "l" + i, title: "T", text: "l" + i }, 0);
    assert.equal(q.size(), 8);
    assert.equal(q.next(9000).event.text, "l0");
});

test("host changes within a minute share one unread mail", () => {
    let t = 1e9;
    const box = m.createMails(() => t);
    const edit = (id, text, at) => box.tell({ id, group: "host_edit", title: "Your career changed", text, at });
    edit("n1", "Budget raised.", t);
    edit("n2", "Norris moved.", t + 20000);
    assert.equal(box.list().length, 1);
    assert.deepEqual(plain(box.list()[0].lines), ["Budget raised.", "Norris moved."]);
    assert.deepEqual(plain(box.counts()), { asks: 0, unread: 1 });
    box.read("n1");
    edit("n3", "One more.", t + 30000);
    assert.equal(box.list().length, 2, "a read mail is not changed behind your back");
    edit("n4", "Long ago.", t - 5000000);
    assert.equal(box.find("n4").read, true);
});

test("an answer asks twice where it matters, is sent once, and a refusal gives the buttons back", async () => {
    const box = m.createMails(() => 5);
    const sent = [];
    let result = { ok: false, reason: "The host is away." };
    box.put({ id: 9, subject: "Rules", actions: [{ id: "yes", label: "Agree", confirm: "Agree for sure?" }, { id: "no", label: "Disagree" }], onAction: (a) => { sent.push(a); return Promise.resolve(result); } });
    assert.equal(box.press("9", "yes"), false);
    assert.equal(box.press("9", "yes"), true);
    assert.equal(box.press("9", "yes"), false, "busy");
    await settle();
    assert.equal(box.find("9").error, "The host is away.");
    assert.equal(box.counts().asks, 1);
    result = { ok: true };
    box.press("9", "yes");
    box.press("9", "yes");
    await settle();
    assert.equal(box.find("9").answer, "Answered: Agree.");
    box.end("9", "Expired");
    assert.equal(box.find("9").ended, null, "an answered mail stays answered");
    assert.equal(box.press("9", "no"), false);
    assert.deepEqual(sent, ["yes", "yes"]);
});

test("a mail that waits for an answer is never dropped for newer mail", () => {
    let t = 1;
    const box = m.createMails(() => ++t);
    box.put({ id: "ask", actions: [{ id: "yes", label: "Agree" }] });
    for (let i = 0; i < 60; i++) box.put({ id: "m" + i, lines: ["x"] });
    assert.equal(box.list().length, 40);
    assert.ok(box.find("ask"));
});

test("the tab keeps the game's own mark first", () => {
    const stock = { showNotification: true, notificationLabel: "3", modifiers: "mailNotification" };
    assert.equal(m.badge(stock, { unreadCount: 3 }, { asks: 0, unread: 0 }), stock);
    assert.equal(m.badge(stock, { unreadCount: 3 }, { asks: 0, unread: 2 }).notificationLabel, "5");
    assert.equal(m.badge(stock, { unreadCount: 3 }, { asks: 1, unread: 1 }).notificationLabel, "!");
    const must = { showNotification: true, notificationLabel: "!", modifiers: "" };
    assert.deepEqual(plain(m.badge(must, { unreadCount: 1, unrespondedCountDilemma: 1 }, { asks: 1, unread: 1 })), must);
});

test("every row can be reached with the wheel, whatever the numbers", () => {
    for (let ours = 0; ours <= 12; ours++)
        for (let career = 0; career <= 20; career++) {
            const seen = new Set();
            let first = 0, skip = 0;
            const lowest = Math.max(0, career - 8);
            for (let step = 0; step < 60; step++) {
                const visible = Array.from({ length: Math.min(8, career - first) }, (_, i) => "c" + (first + i));
                const cut = m.rowsOf(Array.from({ length: ours }, (_, i) => "o" + i), visible, first, skip);
                assert.ok(cut.ours.length + cut.career.length <= 8);
                [...cut.ours, ...cut.career].forEach((x) => seen.add(x));
                const next = m.wheel(1, ours, career, first, skip);
                if (next === null) first = Math.min(lowest, first + 1); else skip = next;
            }
            assert.equal(seen.size, ours + career, `${ours} of ours, ${career} of the career`);
            for (let step = 0; step < 60; step++) {
                const next = m.wheel(-1, ours, career, first, skip);
                if (next === null) first = Math.max(0, first - 1); else skip = next;
            }
            assert.deepEqual([first, skip], [0, 0], "and back to the top");
        }
});

test("room mail leaves the top of the list when it is read and its day is over", () => {
    const all = [{ id: "new", read: false, day: 1 }, { id: "today", read: true, day: 5 }, { id: "old", read: true, day: 4 }, { id: "shown", read: true, day: 4 }];
    assert.deepEqual(plain(m.shown(all, 5, "shown", () => false).map((x) => x.id)), ["new", "today", "shown"]);
});

function world(viewName) {
    let now = 0;
    const log = { required: [], toasts: [], read: [], wraps: {}, errors: [], timers: [], focus: [], pad: false, career: { currentDay: 10 } };
    const removed = { wraps: 0 };
    const part = (name) => ({ [name]: function () { } });
    const mods = {
        "project/utils/NotificationsService": { show: (...a) => log.toasts.push(a) },
        "project/modules/inbox/InboxItem": part("InboxItemSkin"),
        "project/components/PanelWithFocusableChildren": part("PanelWithFocusableChildren"),
        "common/components/ScrollPane": part("ScrollPane"),
        "common/components/Icon": part("Icon"),
        "project/modules/inbox/inboxActions/InboxActionButton": part("InboxActionButton"),
        "common/core/Focus": { set: (key) => log.focus.push(key), ChangeReason: { Dropping: 64 } },
        "common/core/Input": { currentInputMethodIs: () => log.pad },
        "common/core/InputTypes": { InputName: { Up: "Up", Down: "Down", Select: "Select", Thumb_Left_Press: "L3" }, InputMethod: { Gamepad: 1 } },
        "project/utils/VoltaInput": { VoltaInput: {} },
        "common/core/Localisation": { translate: (x) => x },
        "common/util/DateTimeHelper": { daysMonthsWeeksYearsAgo_0DP: (d) => d + " days ago" },
        "project/utils/LocalisationUtil": { teamName: () => "" },
    };
    const only = (name, allowed) => new Proxy(allowed, { get(t, k) { if (k in t) return t[k]; throw new Error(name + "." + String(k) + " must not be used"); } });
    const std = {
        h: (nodeName, attributes, ...children) => ({ nodeName, attributes: attributes || {}, children: children.flat(9).filter((c) => c !== null && c !== undefined && c !== false) }),
        screen: { view: viewName },
        log: { info() { }, warn: (...a) => log.errors.push(a), error: (...a) => log.errors.push(a) },
        after(ms, fn) { const t = { at: now + ms, fn }; log.timers.push(t); return { remove() { log.timers = log.timers.filter((x) => x !== t); } }; },
        game: only("std.game", {
            require: (id) => { log.required.push(id); return Promise.resolve(mods[id] || null); },
            data: only("std.game.data", { get: (c, p) => { log.read.push(c.concat(p).join("/")); return log.career[p]; } }),
        }),
    };
    let onScreen = null;
    const native = Object.assign({}, RealNative, {
        create: () => ({
            wrap: (id, name, spec) => { log.wraps[name] = spec; return { redraw() { log.redraws = (log.redraws || 0) + 1; } }; },
            watchScreen: (fn) => { onScreen = fn; },
            remove: () => { removed.wraps += 1; },
        }),
    });
    let state = { room: { code: "R", team_names: {} }, live: { me: "me", members: [{ id: "h", name: "Host", host: true, team: 4, connected: true }] }, notices: [] };
    const watchers = new Set();
    const store = {
        get: () => state,
        watch(select, fn) { const w = { select, fn, v: select(state) }; watchers.add(w); return () => watchers.delete(w); },
        set(next) { state = Object.assign({}, state, next); for (const w of watchers) { const v = w.select(state); if (v !== w.v) { w.v = v; w.fn(v); } } },
    };
    const lane = amd(source, [kitFor(std, log), native, Teams, Note], { Date: { now: () => now } });
    const run = (ms) => {
        const end = now + ms;
        for (;;) {
            const t = log.timers.filter((x) => x.at <= end).sort((a, b) => a.at - b.at)[0];
            if (!t) break;
            log.timers = log.timers.filter((x) => x !== t);
            now = t.at;
            t.fn();
        }
        now = end;
    };
    return { lane, std, store, log, removed, run, watchers, mods, screen: (name) => onScreen({ name }) };
}

// The shape of the game's inbox: the same classes at the same places, with `count` career mails.
function gameInbox(w, count, extra) {
    const h = w.std.h;
    const did = [];
    class Inbox {
        constructor() {
            this.props = {};
            this.state = Object.assign({ currentLowestVisibleIndex: 0, currentSelectedItemIndex: 0, mailListFocused: true, isFilterBoxOpen: false,
                itemsSortFiltered: Array.from({ length: count }, (_, i) => i), itemsVisible: Array.from({ length: Math.min(8, count) }, (_, i) => i) }, extra);
        }
        getNumOfActiveFilters() { return this.filters || 0; }
        onSelectMailItem(i) { did.push("open " + i); this.state.currentSelectedItemIndex = i; }
        handleInput(e) { did.push("key " + e.inputName); return false; }
        stock() {
            return h("div", null, h("div", { className: "Inbox_root" }, h("div", { className: "Inbox_content" }, h("div", { className: "Inbox_hContent" },
                h("list", { rootClassName: "Inbox_mailList" },
                    h("div", { className: "Inbox_scrollPane", onWheel: () => did.push("wheel") },
                        h("animator", { rootClassName: "Inbox_scrollPaneFDiv" }, this.state.itemsVisible.map((i) => h("career", { rootClassName: "Inbox_item", modifiers: "", toggled: i === this.state.currentSelectedItemIndex, onSelect: (x) => this.onSelectMailItem(x), inboxItemIndex: i })))),
                    h("button", { rootClassName: "Inbox_markAllAsReadButton", onSelect: () => did.push("mark all") })),
                h("content", { rootClassName: "Inbox_mailContent" })))), h("continue", {}));
        }
    }
    const self = new Inbox();
    const draw = () => w.log.wraps.Inbox.render(self.stock(), { props: self.props, state: self.state, self });
    const get = (name) => RealNative.find(draw(), name);
    const rows = () => get("Inbox_scrollPaneFDiv").children;
    const press = (inputName) => self.handleInput({ inputName, button: { isPressed: () => true, isDown: () => false } });
    return { self, draw, get, rows, press, did };
}
const words = (v) => (typeof v === "string" ? [v] : (v.children || []).flatMap(words));
const kinds = (rows) => rows.map((r) => (r.nodeName === "career" ? "career" : "room")).join(" ");

async function hubWithMail(count, extra) {
    const w = world("TeamManagement");
    const stop = w.lane.mount(w.std, w.store);
    await settle();
    w.store.set({ notices: [{ id: "1", kind: "host_edit", text: "Budget [raised].", at: 0 }] });
    return { w, stop, box: gameInbox(w, count, extra) };
}

test("room mail is a row of the game's list and opens in its mail panel, the career's stays closed meanwhile", async () => {
    const { w, stop, box } = await hubWithMail(3);
    assert.equal(kinds(box.rows()), "room career career career");
    const row = box.rows()[0];
    assert.equal(row.nodeName, w.mods["project/modules/inbox/InboxItem"].InboxItemSkin);
    assert.deepEqual([row.attributes.label, row.attributes.sublabel, row.attributes.dateLabel, row.attributes.senderStaffID], ["literal Host", "literal Your career changed", "[TODAY]", 4]);
    assert.match(row.attributes.modifiers, /unread/);
    assert.equal(box.get("Inbox_mailContent").nodeName, "content");
    row.attributes.onSelect();
    const open = box.get("Inbox_mailContent");
    assert.equal(open.nodeName, w.mods["project/components/PanelWithFocusableChildren"].PanelWithFocusableChildren);
    assert.ok(words(open).includes("Budget [raised]."));
    assert.deepEqual(plain(box.rows().map((r) => !!r.attributes.toggled)), [true, false, false, false]);
    assert.doesNotMatch(box.rows()[0].attributes.modifiers, /unread/);
    box.rows()[1].attributes.onSelect(0);
    assert.equal(box.get("Inbox_mailContent").nodeName, "content");
    assert.deepEqual(box.did, ["open 0"], "only the click on the career's own row reached the game");
    assert.deepEqual(w.log.errors, []);
    stop();
});

test("names in other scripts have fonts on our mail only", async () => {
    const { stop, box } = await hubWithMail(1);
    box.rows()[0].attributes.onSelect();
    assert.match(box.rows()[0].attributes.rootClassName, /f1m-inbox-row/);
    assert.match(box.get("Inbox_mailContent").attributes.rootClassName, /f1m-inbox-mail/);
    assert.doesNotMatch(String(box.rows()[1].attributes.rootClassName), /f1m-/);
    const rules = read("inbox.css").split("\n").filter(Boolean);
    for (const rule of rules) {
        rule.split("{")[0].split(",").forEach((s) => assert.match(s.trim(), /^\.f1m-inbox-(row|mail)\b/));
        assert.match(rule, /font-family: (F1|Display|Paragraph)Font, Mp\1Ru, Mp\1Jp;/);
    }
    stop();
});

test("the screen is the game's untouched one with no room mail, with a filter, and scrolled down", async () => {
    const { w, stop, box } = await hubWithMail(3);
    box.self.filters = 1;
    const stock = box.self.stock();
    assert.equal(w.log.wraps.Inbox.render(stock, { props: {}, state: box.self.state, self: box.self }), stock);
    stop();
    const other = await hubWithMail(12, { currentLowestVisibleIndex: 2 });
    assert.equal(kinds(other.box.rows()), Array(8).fill("career").join(" "));
    other.stop();
    const empty = world("TeamManagement");
    const off = empty.lane.mount(empty.std, empty.store);
    await settle();
    const bare = gameInbox(empty, 3);
    const tree = bare.self.stock();
    assert.equal(empty.log.wraps.Inbox.render(tree, { props: {}, state: bare.self.state, self: bare.self }), tree);
    off();
});

test("no more than eight rows are drawn, and the wheel reaches the one that made room", async () => {
    const { stop, box } = await hubWithMail(8);
    assert.equal(kinds(box.rows()), "room" + " career".repeat(7));
    box.get("Inbox_scrollPane").attributes.onWheel({ deltaY: 1 });
    assert.equal(kinds(box.rows()), Array(8).fill("career").join(" "));
    assert.deepEqual(box.did, []);
    box.get("Inbox_scrollPane").attributes.onWheel({ deltaY: 1 });
    assert.deepEqual(box.did, ["wheel"], "then the game scrolls its own");
    box.get("Inbox_scrollPane").attributes.onWheel({ deltaY: -1 });
    assert.equal(kinds(box.rows()), "room" + " career".repeat(7));
    stop();
});

test("the pad walks our rows, and no key reaches the career's mail while ours is open", async () => {
    const { w, stop, box } = await hubWithMail(3);
    w.log.pad = true;
    box.draw();
    box.press("Down");
    assert.deepEqual(box.did, ["key Down"]);
    box.press("Up");
    const open = () => box.get("Inbox_mailContent").nodeName !== "content";
    assert.ok(open(), "up from the first career mail");
    for (const k of ["Up", "Select", "L3"]) assert.equal(box.press(k), true, k);
    assert.deepEqual(box.did, ["key Down"]);
    assert.ok(open());
    box.press("Down");
    assert.ok(!open());
    assert.deepEqual(box.did, ["key Down", "open 0"]);
    box.self.state.mailListFocused = false;
    box.press("Up");
    assert.equal(box.did.at(-1), "key Up", "a key in the mail is the game's");
    stop();
    assert.ok(!Object.hasOwn(box.self, "handleInput"), "the game's own key handling is back");
});

test("a mail the game opens closes ours", async () => {
    const { stop, box } = await hubWithMail(3);
    const open = () => box.get("Inbox_mailContent").nodeName !== "content";
    box.rows()[0].attributes.onSelect();
    assert.ok(open());
    box.self.props = { context: ["Mail", "3"] };
    assert.ok(!open());
    box.rows()[0].attributes.onSelect();
    box.self.state.currentSelectedItemIndex = 2;
    assert.ok(!open());
    stop();
});

test("a mail with a question has the game's buttons and its answer mark", async () => {
    const { w, stop, box } = await hubWithMail(1);
    w.lane.showMail({ id: "q", subject: "Shorter weekends?", from: "Jo", lines: ["Skip practice."], actions: [{ id: "yes", label: "Agree" }, { id: "no", label: "Disagree" }], onAction: () => ({ ok: true }) });
    const row = box.rows().find((r) => r.attributes.sublabel === "literal Shorter weekends?");
    assert.match(row.attributes.modifiers, /mustRespond/);
    row.attributes.onSelect();
    const Button = w.mods["project/modules/inbox/inboxActions/InboxActionButton"].InboxActionButton;
    const buttons = () => box.get("InboxActionsRoot_section")?.children.filter((b) => b.nodeName === Button) || [];
    assert.deepEqual(plain(buttons().map((b) => b.attributes.label)), ["literal Agree", "literal Disagree"]);
    w.log.pad = true;
    box.press("Select");
    assert.equal(w.log.focus[0], buttons()[0].attributes.manualFocusKey);
    buttons()[0].attributes.onSelect();
    await settle();
    assert.equal(buttons().length, 0);
    assert.ok(words(box.get("Inbox_mailContent")).includes("Answered: Agree."));
    stop();
});

test("mark all as read reads ours too", async () => {
    const { w, stop, box } = await hubWithMail(2);
    box.get("Inbox_markAllAsReadButton").attributes.onSelect();
    assert.deepEqual(box.did, ["mark all"]);
    const tab = w.log.wraps.InboxNavTab.render({ attributes: { showNotification: false } }, { state: { unreadCount: 0 } });
    assert.equal(tab.attributes.showNotification, false);
    stop();
});

test("in the hub: a mail for a host change and a mark on the tab, a toast for a deadline, one after the other", async () => {
    const { w, stop } = await hubWithMail(1);
    w.run(9000);
    assert.equal(w.log.toasts.length, 0);
    const tab = w.log.wraps.InboxNavTab.render({ attributes: { showNotification: false } }, { state: { unreadCount: 0 } });
    assert.equal(tab.attributes.notificationLabel, "1");
    w.store.set({ notices: [{ id: "2", kind: "deadline", text: "Settled.", at: 0 }] });
    w.run(2000);
    const host = w.store.get().live.members[0];
    w.store.set({ live: { me: "me", members: [host, { id: "jo", name: "Jo", connected: true }] } });
    w.run(1500);
    assert.deepEqual(w.log.toasts.map((t) => t[0]), ["Deadline passed"]);
    w.run(9000);
    assert.deepEqual(w.log.toasts.map((t) => t[0]), ["Deadline passed", "Jo joined the room"]);
    assert.equal(w.log.timers.length, 0, "nothing runs while nothing happens");
    assert.deepEqual(w.log.errors, []);
    stop();
});

test("the career is only read: a fixed list of the game's modules, one value, no event and no write", async () => {
    const { w, stop, box } = await hubWithMail(3);
    box.rows()[0].attributes.onSelect();
    box.draw();
    const allowed = Object.keys(w.mods);
    assert.deepEqual(w.log.required.filter((id) => !allowed.includes(id)), []);
    assert.deepEqual([...new Set(w.log.read)], ["Calendar/currentDay"]);
    assert.deepEqual(box.did, [], "opening ours told the game nothing");
    assert.doesNotMatch(source, /engine\.send|sendEvent|setValue|createContext|deleteContext|SendEmail|career\.mail|flow\.|_itemsAll/);
    stop();
});

test("in a race weekend there is no inbox: a mail is told once as a toast and nothing of the inbox is touched", async () => {
    const w = world("RaceWeekend");
    const stop = w.lane.mount(w.std, w.store);
    await settle();
    for (let i = 0; i < 2; i++) w.lane.showMail({ id: "q", subject: "Shorter weekends?", actions: [{ id: "yes", label: "Agree" }] });
    w.run(9000);
    assert.deepEqual(w.log.toasts.map((t) => t[0]), ["Shorter weekends?"]);
    assert.deepEqual(Object.keys(w.log.wraps), []);
    stop();
});

test("leaving the room or the inbox takes everything away", async () => {
    const { w, stop, box } = await hubWithMail(3);
    box.rows();
    assert.ok(Object.hasOwn(box.self, "handleInput"));
    w.screen("Home");
    assert.ok(!Object.hasOwn(box.self, "handleInput"));
    w.store.set({ notices: [{ id: "2", kind: "deadline", text: "Settled.", at: 0 }] });
    stop();
    assert.equal(w.log.timers.length + w.watchers.size, 0);
    assert.equal(w.removed.wraps, 1);
    assert.equal(w.log.kit, "out");
    const early = world("TeamManagement");
    early.lane.mount(early.std, early.store)();
    await settle();
    assert.deepEqual(Object.keys(early.log.wraps), [], "gone before the game's modules arrived");
});

test("a text longer than its toast goes on in the next one, and long names make way for what happened", () => {
    const said = "Oliver Bearman joins Haas from Ferrari as a race driver, and Haas pay the whole salary until the season ends.";
    const pages = plain(m.pagesOf({ title: "Driver market", text: said, tone: "live", icon: "helmet" }));
    assert.equal(pages.map((p) => p.text).join(" "), said);
    assert.ok(pages.every((p) => p.title === "Driver market" && p.ms >= 3000));
    const long = "Alexander-Maximilian Featherston";
    assert.equal(m.noteTitle({ who: [long], verb: "joined the room" }), long + " joined the room");
    for (const n of [2, 3, 6]) {
        const title = m.noteTitle({ who: Array(n).fill(long), verb: "lost the connection" });
        assert.match(title, /^Alexander-Max.*lost the connection$/);
        assert.equal(plain(m.pagesOf({ who: Array(n).fill(long), verb: "lost the connection", tone: "live", icon: "team" }))[0].title, title);
    }
    const wide = "W".repeat(32);
    assert.match(told([jo({ name: wide })], [jo({ name: wide, team: 2 })])[0][0], /^W+\u2026 runs McLaren$/);
});

test("a long text is shown by the toast in turn, in the element that gives it its colour", async () => {
    const w = world("RaceWeekend");
    const stop = w.lane.mount(w.std, w.store);
    await settle();
    const body = "The first long sentence of a message that the game has no room for in one bar. ".repeat(3).trim();
    w.lane.notify.show({ kind: "info", title: "The room", body });
    w.run(40000);
    assert.ok(w.log.toasts.length > 1);
    assert.equal(w.log.toasts.map((t) => t[4].description.children[0]).join(" "), body);
    assert.ok(w.log.toasts.every((t) => t[4].description.attributes.style.color === "#F7F4F1"));
    stop();
});
