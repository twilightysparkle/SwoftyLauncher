import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const source = fs.readFileSync(path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer/mp/chat.js"), "utf8");
const plain = (x) => JSON.parse(JSON.stringify(x));
const NOW = new Date(2026, 5, 10, 14, 5).getTime();
const flush = async () => { for (let i = 0; i < 8; i++) await Promise.resolve(); };

class Signal {
    list = [];
    add(f) { this.list.push(f); }
    remove(f) { this.list = this.list.filter((x) => x !== f); }
    dispatch(e) { return this.list.reduce((hit, f) => f(e) || hit, false); }
}

// A small page: elements stay the same between draws while their key and place do, as in the game's Preact.
function page({ screen = "hub", view = "TeamManagement", options = {}, input = true } = {}) {
    options = { chat_send: true, ...options };
    let clock = NOW;
    const timers = [];
    const document = { activeElement: null };
    const windowListeners = {};
    const mounts = [];
    const saved = {};
    const played = [];
    const h = (type, props, ...children) => ({ type, props: props || {}, children: children.flat(Infinity).filter((c) => c !== null && c !== undefined && c !== false) });

    function element(tag) {
        const el = {
            tag, value: "", scrollTop: 0, scrollHeight: 500, clientHeight: 100, parentNode: null, handlers: {},
            focus() { if (document.activeElement !== el) { document.activeElement = el; el.handlers.onFocus?.({}); } },
            blur() { if (document.activeElement === el) { document.activeElement = null; el.handlers.onBlur?.({}); } },
        };
        return el;
    }
    function paint(mount) {
        const before = mount.els;
        const els = new Map();
        const walk = (v, at, parent) => {
            if (v === null || v === undefined || v === false) return null;
            if (typeof v !== "object") return { text: String(v) };
            if (typeof v.type === "function") return walk(v.type({ ...v.props, children: v.children }), at, parent);
            const el = before.get(at) || element(v.type);
            els.set(at, el);
            el.parentNode = parent;
            el.className = v.props.className || "";
            el.handlers = v.props;
            if (v.props.ref && v.props.ref !== el.ref) el.ref = v.props.ref;
            const kids = v.children.map((c, i) => walk(c, at + "/" + (c && c.props && c.props.key !== undefined ? c.props.key : i), el)).filter(Boolean);
            return { el, props: v.props, kids };
        };
        mount.tree = mount.on ? walk(h(mount.component, mount.props), "0", null) : null;
        mount.els = els;
        for (const [at, el] of before) if (!els.has(at)) { el.ref?.(null); if (document.activeElement === el) document.activeElement = null; }
        for (const [at, el] of els) if (!before.has(at)) el.ref?.(el);
    }

    const gameInput = { onShouldBlockInput: new Signal(), isTextInputOccurring: () => document.activeElement?.tag === "input" };
    const modules = {
        "common/core/Input": gameInput,
        "common/core/InputTypes": { InputName: { Cancel: "UI_Cancel" } },
        "project/modules/raceWeekend/RaceView": { onRaceScreenshotView: new Signal() },
    };
    const bus = {};
    const where = { current: screen, view, covered: false, is: (id) => where.current === id };
    const std = {
        h, addon: { id: "a" }, screen: where, menu: { isOpen: false }, log: { warn(m) { played.push("WARN " + m); } },
        option: (k, d) => (k in options ? options[k] : d),
        setOption: (k, v) => { saved[k] = v; options[k] = v; },
        after(ms, fn) {
            const t = { at: clock + ms, fn };
            timers.push(t);
            return { remove() { const i = timers.indexOf(t); if (i >= 0) timers.splice(i, 1); } };
        },
        events: { on(name, fn) { bus[name] = fn; return { remove() { delete bus[name]; } }; } },
        game: { require: (id) => (input || !id.startsWith("common/") ? Promise.resolve(modules[id]) : Promise.reject(new Error("no " + id))) },
        ui: {
            mount(area, component, props) {
                const m = { area, component, props, els: new Map(), on: true };
                mounts.push(m);
                paint(m);
                return { update() { if (m.on) paint(m); }, remove() { m.on = false; paint(m); mounts.splice(mounts.indexOf(m), 1); } };
            },
        },
    };

    const watchers = [];
    let state = {
        room: { code: "ROOM" },
        live: { me: "m1", members: [{ id: "m1", name: "Me", team: 1 }, { id: "m2", name: "Alex", team: 2, host: true }, { id: "m3", name: "Sam", team: 3 }] },
        chat: null,
    };
    let reads = 0;
    const store = {
        get: () => state,
        watch(select, fn) { const w = { select, fn }; watchers.push(w); return () => watchers.splice(watchers.indexOf(w), 1); },
        openChat() { reads++; return () => { reads--; }; },
    };
    const sent = [];
    const reply = { value: { ok: true, reason: null } };
    const act = { chat: (a) => { sent.push(a.body); return Promise.resolve(reply.value); } };

    const node = (tag) => (p) => h(tag, { className: "kit-" + tag, end: p.end, onClick: p.onSelect ? () => p.onSelect(p.userData) : undefined },
        ...[p.over, p.text, p.label, p.name, p.title, p.end, p.stateText].filter((x) => x !== undefined), p.children);
    const Kit = { cls: (...a) => a.filter(Boolean).join(" "), PlayerName: node("name"), Title: node("title"), Button: node("button"), Row: node("row"), Rule: node("rule"), Icon: node("icon"), TeamMark: node("mark") };
    Kit.h = h;
    Kit.ready = () => Promise.resolve(true);
    Kit.Panel = (p) => h("div", { className: p.className, ref: p.elRef, end: p.onClose }, p.title, p.sub, p.children);
    Kit.IconButton = (p) => h("div", { className: p.className, ref: p.elRef, style: p.style, onClick: p.onSelect, count: p.count, icon: p.icon }, p.count || null);
    const Motion = { enter() {}, leave: () => Promise.resolve(true), stop() {}, sound: (k) => played.push(k) };
    let made = null;
    vm.runInNewContext(source, {
        define: (_d, f) => { made = f(Kit, Motion); }, document, Promise, Array, JSON,
        Date: class extends Date { constructor(...a) { super(...(a.length ? a : [clock])); } static now() { return clock; } },
        window: {
            addEventListener(n, f) { (windowListeners[n] ||= []).push(f); },
            removeEventListener(n, f) { windowListeners[n] = windowListeners[n].filter((x) => x !== f); },
        },
    });

    const text = (n) => (!n ? "" : n.text !== undefined ? n.text : n.kids.map(text).join(" "));
    const find = (n, cls, out = []) => {
        if (!n || n.text !== undefined) return out;
        if ((" " + (n.props.className || "") + " ").includes(" " + cls + " ")) out.push(n);
        n.kids.forEach((k) => find(k, cls, out));
        return out;
    };
    const p = {
        chat: made, std, store, act, document, gameInput, modules, bus, where, saved, sent, reply, played, mounts, windowListeners, watchers, timers,
        get reads() { return reads; },
        set(next) { state = { ...state, ...next }; watchers.slice().forEach((w) => w.fn(w.select(state))); },
        lines(...ls) { p.set({ chat: { lines: ls, ready: true, error: null, send_error: null } }); },
        area: (a) => mounts.find((m) => m.area === a) || null,
        text: (a) => (p.area(a) ? text(p.area(a).tree) : null),
        find: (a, cls) => (p.area(a) ? find(p.area(a).tree, cls) : []),
        async wait(ms) {
            await flush();
            const end = clock + ms;
            for (;;) {
                timers.sort((a, b) => a.at - b.at);
                if (!timers.length || timers[0].at > end) break;
                const t = timers.shift();
                clock = Math.max(clock, t.at);
                t.fn();
                await flush();
            }
            clock = end;
        },
        key(type, keyCode, more = {}) {
            const e = { keyCode, stopped: false, prevented: false, stopImmediatePropagation() { e.stopped = true; }, preventDefault() { e.prevented = true; }, ...more };
            (windowListeners[type] || []).forEach((f) => f(e));
            return e;
        },
        blocks: (inputName = "UI_TogglePause", pressed = true) => gameInput.onShouldBlockInput.dispatch({ inputName, button: { isPressed: () => pressed } }),
        write(value) { document.activeElement.value = value; document.activeElement.handlers.onInput({}); },
    };
    return p;
}

let serial = 0;
const line = (name, body, more = {}) => ({ id: "c" + ++serial, name, body, at: NOW, ...more });
async function started(opts) {
    const p = page(opts);
    p.stop = p.chat.mount(p.std, p.store, p.act);
    await flush();
    return p;
}
async function pressT(p) { p.key("keydown", 84); p.key("keyup", 84); await p.wait(400); }

const { model } = page().chat;

test("player text loses control characters, hidden characters and piled marks, and is cut to its limit", () => {
    assert.equal(model.clean("  box \n\t now\u0000 ", 300), "box now");
    assert.equal(model.clean("abc\u202egnp.exe\u2066x\u200by", 300), "abcgnp.exexy");
    assert.equal(model.clean("a" + "\u0301".repeat(40), 300), "a\u0301\u0301");
    assert.equal(Array.from(model.clean("\u{1f3ce}".repeat(400), 300)).length, 300);
    assert.equal(model.clean(null, 300), "");
    assert.equal(model.clean("<b>hi</b> [RACE_NAME_16]", 300), "<b>hi</b> [RACE_NAME_16]");
});

test("only text with a long word is cut into parts, and nothing of it is lost", () => {
    assert.equal(model.pieces("a normal line"), null);
    const cut = plain(model.pieces("go " + "\u{1f3ce}".repeat(30)));
    assert.equal(cut[0].last, true);
    assert.ok(cut.every((c) => Array.from(c.text).length <= model.PIECE));
    assert.equal(cut.slice(1).map((c) => c.text).join(""), "\u{1f3ce}".repeat(30));
});

test("two players with one name get no team colour, and a member id settles it", () => {
    const state = { room: {}, live: { me: "a", members: [{ id: "a", name: "X", team: 1 }, { id: "b", name: "X", team: 2 }] } };
    assert.equal(model.sender(state, { name: "X" }), null);
    assert.equal(model.isMine(state, { name: "X" }), false);
    assert.equal(model.sender(state, { name: "X", member: "b" }).team, 2);
});

test("a mute follows the player, not their name, when the line says who wrote it", () => {
    const state = { room: {}, live: { me: "a", members: [{ id: "b", name: "New name", team: 2 }] } };
    const muted = model.parseMuted('[{"id":"b","name":"Old name"}]');
    assert.equal(model.isMuted(state, { name: "New name" }, muted), true);
    assert.equal(model.isMuted(state, { name: "Old name", member: "c" }, muted), false);
    assert.equal(model.isMuted({ room: {}, live: { me: "a", members: [] } }, { name: "Third name", member: "b" }, muted), true, "renamed and gone");
    assert.equal(model.isMuted(state, { name: "New name", system: "joined" }, muted), false);
    assert.deepEqual(plain(model.toggleMuted(muted, { id: "b", name: "New name" })), []);
    assert.deepEqual(plain(model.parseMuted("not json")), []);
    assert.deepEqual(plain(model.parseMuted('{"a":1}')), []);
});

test("lines of one player close together share a name, and a time shows its day when it is not today", () => {
    const state = { room: {}, live: { members: [] }, chat: { lines: [line("A", "1"), line("A", "2"), line("B", "3"), line("", "x", { system: "joined" }), line("B", "4")] } };
    assert.deepEqual(plain(model.rows(state, [], NOW)).map((r) => r.first), [true, false, true, true, true]);
    assert.equal(model.clock(NOW, NOW), "14:05");
    assert.equal(model.clock(NOW - 86400000, NOW), "9/6 14:05");
    assert.equal(model.clock(undefined, NOW), "");
});

test("the panel shows player text as text", async () => {
    const p = await started();
    p.lines(line("Alex", "<img src=x> [HOME]"), line("System", "Sam joined", { system: "joined" }));
    p.chat.open();
    assert.match(p.text("screen"), /<img src=x> \[HOME\]/);
    assert.equal(p.find("screen", "mp-chat-system").length, 1);
    assert.doesNotMatch(source, /innerHTML|insertAdjacentHTML|document\.write/);
});

test("while the player types the game gets no button at all, and gets them back when Escape is up", async () => {
    const p = await started();
    assert.equal(p.blocks(), false);
    await pressT(p);
    assert.ok(p.document.activeElement);
    for (const name of ["UI_TogglePause", "UI_Select", "UI_Left", "UI_HideUI", "UI_ToggleOptions"]) assert.equal(p.blocks(name), true, name);
    const e = p.key("keydown", 27);
    assert.ok(e.stopped && e.prevented);
    assert.equal(p.document.activeElement, null);
    assert.equal(p.blocks("UI_Cancel"), true, "the game sees the same Escape a frame later");
    await p.wait(50);
    assert.ok(p.area("screen"), "the first Escape only ends the typing");
    p.key("keyup", 27);
    await p.wait(130);
    assert.equal(p.blocks(), false);
    p.key("keydown", 27);
    p.key("keyup", 27);
    await p.wait(130);
    assert.equal(p.area("screen"), null, "the second one closes the panel");
    assert.equal(p.blocks("UI_Cancel"), false);
});

test("the game's own Cancel press closes too, once per press", async () => {
    const p = await started();
    await pressT(p);
    assert.equal(p.blocks("UI_Cancel"), true);
    await p.wait(0);
    assert.equal(p.document.activeElement, null);
    p.key("keydown", 27);
    assert.ok(p.area("screen"), "the page's key event of the same press closes nothing more");
    await p.wait(600);
    assert.equal(p.blocks("UI_Cancel"), true);
    await p.wait(0);
    assert.equal(p.area("screen"), null);
});

test("losing the focus, a click elsewhere or a new screen always gives the keys back", async () => {
    const p = await started();
    await pressT(p);
    p.document.activeElement.blur();
    await p.wait(130);
    assert.equal(p.blocks(), false);
    await pressT(p);
    (p.windowListeners.mousedown || []).forEach((f) => f({ target: { className: "Home_root", parentNode: null } }));
    await p.wait(130);
    assert.equal(p.blocks(), false);
    await pressT(p);
    p.bus.screen({ id: "other", previous: "hub" });
    await p.wait(130);
    assert.equal(p.blocks("UI_Cancel"), false);
    assert.equal(p.area("screen"), null);
});

test("T does nothing in a game text field, in the menu, with Ctrl, or when it only ends there", async () => {
    const p = await started();
    p.document.activeElement = { tag: "input" };
    await pressT(p);
    assert.equal(p.area("screen"), null);
    p.document.activeElement = null;
    p.std.menu.isOpen = true;
    await pressT(p);
    p.std.menu.isOpen = false;
    p.key("keydown", 84, { ctrlKey: true });
    p.key("keyup", 84);
    p.key("keyup", 84);
    await p.wait(400);
    assert.equal(p.area("screen"), null);
});

test("without the game's input module there is no field, only phrases", async () => {
    const p = await started({ input: false });
    p.chat.open();
    assert.equal(p.find("screen", "mp-chat-input").length, 0);
    assert.match(p.text("screen"), /write from the launcher/);
    p.find("screen", "mp-chat-phrase")[0].props.onMouseDown({ preventDefault() {} });
    assert.deepEqual(p.sent, ["Ready"]);
});

test("a refused message keeps its text and says why, an accepted one clears", async () => {
    const p = await started();
    await pressT(p);
    p.reply.value = { ok: false, reason: "You are muted." };
    p.write("hello");
    p.key("keydown", 13);
    await flush();
    assert.equal(p.document.activeElement.value, "hello");
    assert.match(p.text("screen"), /You are muted\./);
    p.reply.value = { ok: true };
    p.key("keydown", 13);
    await flush();
    assert.equal(p.document.activeElement.value, "");
    assert.deepEqual(p.sent, ["hello", "hello"]);
});

test("a session shows new lines only: no old, system or muted ones, and they go by themselves", async () => {
    const p = await started({ screen: "weekend", view: "RaceWeekend", options: { chat_muted: '[{"id":"m3","name":"Sam"}]' } });
    const old = line("Alex", "from before");
    p.lines(old);
    assert.equal(p.area("weekend.bottom"), null);
    p.lines(old, line("Alex", "box now"), line("Sam", "muted words"), line("", "Sam left", { system: "left" }));
    assert.match(p.text("weekend.bottom"), /box now/);
    assert.doesNotMatch(p.text("weekend.bottom"), /from before|muted words|Sam left/);
    assert.deepEqual(p.played, ["join"]);
    assert.equal(p.blocks("UI_Cancel"), false, "a line on screen takes no keys");
    await p.wait(9500);
    assert.equal(p.area("weekend.bottom"), null);
    assert.equal(p.chat.unread(), 1);
});

test("in a session T, arrow down and Enter answer with a phrase and give the keys back at once", async () => {
    const p = await started({ screen: "weekend", view: "RaceWeekend" });
    p.lines(line("Alex", "all set?"));
    await pressT(p);
    assert.ok(p.find("weekend.bottom", "mp-chat-input").length);
    p.key("keydown", 40);
    p.key("keydown", 13);
    assert.equal(p.document.activeElement, null);
    assert.equal(p.blocks("UI_Select"), true, "the game sees the same Enter a frame later");
    await p.wait(300);
    assert.equal(p.blocks("UI_Select"), true, "and while it is held");
    p.key("keyup", 13);
    await p.wait(130);
    assert.equal(p.blocks("UI_Select"), false);
    assert.deepEqual(p.sent, [model.SESSION[0]]);
    assert.equal(p.find("weekend.bottom", "mp-chat-input").length, 0);
});

test("the switches are kept in this PC's options and hide what they should", async () => {
    const p = await started({ screen: "weekend", view: "RaceWeekend" });
    const first = line("Alex", "one");
    p.lines(first);
    p.chat.open("mute");
    const rows = p.find("screen", "kit-row");
    assert.equal(rows.length, 3);
    assert.ok(rows.every((r) => r.props.end === undefined), "kit's row takes no clicks on its end part");
    rows[2].props.onClick();
    rows[0].props.onClick();
    assert.equal(p.saved.chat_live, false);
    assert.deepEqual(JSON.parse(p.saved.chat_muted), [{ id: "m2", name: "Alex" }]);
    p.chat.close();
    p.lines(first, line("Alex", "two"), line("Sam", "three"));
    assert.equal(p.area("weekend.bottom"), null);
    assert.equal(p.chat.unread(), 1, "a muted player's lines are not counted");
    assert.deepEqual(p.sent, []);
});

test("the unread number is kept over views for the same room only", async () => {
    const a = line("Alex", "a");
    const b = line("Alex", "b");
    const p = await started({ options: { chat_seen: "ROOM " + a.id } });
    p.lines(a, b);
    assert.equal(p.chat.unread(), 1);
    assert.match(p.text("hub"), /1/);
    p.chat.open();
    assert.equal(p.chat.unread(), 0);
    p.chat.close();
    assert.equal(p.saved.chat_seen, "ROOM " + b.id);
    const q = await started({ options: { chat_seen: "OTHER " + a.id } });
    q.lines(a, b);
    assert.equal(q.chat.unread(), 0, "a room that was never read starts at nothing");
});

test("hiding the game's race UI hides the chat with it", async () => {
    const p = await started({ screen: "weekend", view: "RaceWeekend" });
    p.modules["project/modules/raceWeekend/RaceView"].onRaceScreenshotView.dispatch(true);
    assert.equal(p.text("weekend"), "");
    await pressT(p);
    assert.equal(p.area("weekend.bottom"), null);
});

test("another lane can place the header entry, and gets the fallback back", async () => {
    const p = await started();
    assert.equal(p.find("hub", "mp-chat-entry").length, 1);
    p.find("hub", "mp-chat-entry")[0].props.onClick();
    assert.ok(p.area("screen"), "the button opens the panel");
    p.find("screen", "mp-chat-panel")[0].props.end();
    await p.wait(500);
    assert.equal(p.area("screen"), null, "its close button closes it");
    const undo = p.chat.place();
    assert.equal(p.text("hub"), "");
    undo();
    assert.equal(p.find("hub", "mp-chat-entry").length, 1);
});

test("a session shows one line at a time, the newest", async () => {
    const p = await started({ screen: "weekend", view: "RaceWeekend" });
    p.lines();
    p.lines(line("Alex", "first words"), line("Alex", "second words"));
    assert.equal(p.find("weekend.bottom", "mp-chat-radio").length, 1);
    assert.match(p.text("weekend.bottom"), /second words/);
    assert.equal(p.chat.unread(), 2, "the other one still counts");
});

test("a session line with a long word is cut early enough to show that it goes on", async () => {
    const p = await started({ screen: "weekend", view: "RaceWeekend" });
    p.lines();
    p.lines(line("Alex", "W".repeat(60) + " and more words that follow after it"));
    assert.match(p.text("weekend.bottom"), /\u2026/);
});

test("with sending off T stays the game's, no field and no phrase shows, and reading and muting go on", async () => {
    for (const chat_send of [false, undefined]) {
        for (const at of [{}, { screen: "weekend", view: "RaceWeekend" }]) {
            const p = await started({ ...at, options: { chat_send } });
            p.lines();
            p.lines(line("Alex", "hello"));
            await pressT(p);
            assert.equal(p.document.activeElement, null);
            assert.equal(p.area("screen"), null, "T opens nothing");
            assert.equal(p.blocks("UI_Select"), false);
            p.chat.open();
            await p.wait(100);
            assert.match(p.text("screen"), /hello/);
            assert.equal(p.find("screen", "mp-chat-input").length + p.find("screen", "mp-chat-phrase").length, 0);
            assert.equal(p.document.activeElement, null);
            assert.equal(p.find(at.screen || "hub", "mp-chat-entry-key").length, 0);
            p.chat.open("mute");
            assert.equal(p.find("screen", "kit-row").length, 3);
            assert.deepEqual(p.sent, []);
        }
    }
});

test("switching sending off while typing gives the keys back", async () => {
    const p = await started({ screen: "weekend", view: "RaceWeekend" });
    await pressT(p);
    assert.equal(p.blocks("UI_Select"), true);
    p.bus.option({ key: "chat_send", value: false });
    await p.wait(600);
    assert.equal(p.document.activeElement, null);
    assert.equal(p.blocks("UI_Select"), false);
    assert.equal(p.find("weekend.bottom", "mp-chat-input").length, 0);
    p.bus.option({ key: "chat_send", value: true });
    await pressT(p);
    assert.equal(p.document.activeElement?.tag, "input");
});

test("the hub entry follows the game's cog when a tab is added", async () => {
    const p = await started();
    let cog = 900;
    const entry = () => p.find("hub", "mp-chat-entry-hub")[0];
    const left = () => parseInt(entry().props.style?.left ?? "980", 10);
    p.document.querySelector = () => ({ getBoundingClientRect: () => ({ right: cog, width: 40 }) });
    entry().el.offsetLeft = 980;
    entry().el.getBoundingClientRect = () => ({ left: left() + 100 });
    await p.wait(1000);
    assert.equal(left() + 100, 914);
    cog = 962;
    await p.wait(1000);
    assert.equal(left() + 100, 976);
});

test("leaving the room while typing removes everything", async () => {
    const p = await started({ screen: "weekend", view: "RaceWeekend" });
    p.lines(line("Alex", "hi"));
    p.chat.open();
    await pressT(p);
    p.stop();
    await p.wait(20000);
    assert.equal(p.mounts.length, 0);
    assert.equal(p.watchers.length, 0);
    assert.equal(p.reads, 0);
    assert.deepEqual(Object.keys(p.bus), [], "no std.events listener stays");
    assert.equal(p.gameInput.onShouldBlockInput.list.length, 0);
    assert.equal(p.modules["project/modules/raceWeekend/RaceView"].onRaceScreenshotView.list.length, 0);
    assert.ok(Object.values(p.windowListeners).every((l) => l.length === 0));
    assert.equal(p.document.activeElement, null);
    p.chat.open();
    p.stop();
    assert.equal(p.mounts.length, 0);
    assert.deepEqual(p.played.filter((x) => String(x).startsWith("WARN")), []);
});
