import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { placeIn } from "./place-module.mjs";
import { clockIn } from "./clock-module.mjs";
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

const text = (n) => (!n ? "" : n.text !== undefined ? n.text : n.kids.map(text).join(" "));

// A small page: elements stay the same between draws while their key and place do, as in the game's Preact. Also as
// there, a part that is taken out leaves its elements for the next one of its kind: only their style is cleared, a class
// or ref that didn't change is not written or called again.
function page({ screen = "hub", view = "TeamManagement", options = {}, input = true } = {}) {
    options = { chat_send: true, ...options };
    let clock = NOW;
    const timers = [];
    const document = { activeElement: null };
    const windowListeners = {};
    const mounts = [];
    const left = new Map();
    const saved = {};
    const played = [];
    const logged = [];
    const h = (type, props, ...children) => ({ type, props: props || {}, children: children.flat(Infinity).filter((c) => c !== null && c !== undefined && c !== false) });

    function element(tag) {
        const el = {
            tag, className: "", style: {}, value: "", scrollTop: 0, scrollHeight: 500, clientHeight: 100, parentNode: null, handlers: {},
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
            const again = before.get(at) ? null : mount.kept.get(at);
            const el = before.get(at) || (again && again.tag === v.type ? again : element(v.type));
            els.set(at, el);
            el.parentNode = parent;
            if (el.drawn !== (v.props.className || "")) el.className = el.drawn = v.props.className || "";
            el.handlers = v.props;
            if (v.props.ref !== el.ref) { el.ref = v.props.ref; el.told = false; }
            const kids = v.children.map((c, i) => walk(c, at + "/" + (c && c.props && c.props.key !== undefined ? c.props.key : i), el)).filter(Boolean);
            return { el, props: v.props, kids };
        };
        mount.tree = mount.on ? walk(h(mount.component, mount.props), "0", null) : null;
        mount.els = els;
        for (const [at, el] of els) if (!before.has(at)) { mount.kept.delete(at); if (!el.told) { el.told = true; el.ref?.(el); } }
        for (const [at, el] of before) if (!els.has(at)) { el.ref?.(null); el.style = {}; mount.kept.set(at, el); if (document.activeElement === el) document.activeElement = null; }
    }
    // ".a .b": the first element of class b inside one of class a.
    document.querySelector = (q) => {
        const names = q.split(/\s+/).map((n) => n.slice(1));
        const is = (el, n) => (" " + el.className + " ").includes(" " + n + " ");
        for (const m of mounts) for (const el of m.els.values()) {
            if (!is(el, names.at(-1))) continue;
            let i = names.length - 2;
            for (let up = el.parentNode; up && i >= 0; up = up.parentNode) if (is(up, names[i])) i--;
            if (i < 0) return el;
        }
        return null;
    };

    const gameInput = { onShouldBlockInput: new Signal(), isTextInputOccurring: () => document.activeElement?.tag === "input" };
    const modules = {
        "common/core/Input": gameInput,
        "common/core/InputTypes": { InputName: { Cancel: "UI_Cancel", Select: "UI_Select", Up: "UI_Up", Down: "UI_Down" } },
        "project/modules/raceWeekend/RaceView": { onRaceScreenshotView: new Signal() },
    };
    const bus = {};
    const where = { current: screen, view, covered: false, is: (id) => where.current === id };
    const std = {
        h, addon: { id: "a" }, screen: where, menu: { isOpen: false }, log: { info(m) { logged.push(m); }, warn(m) { played.push("WARN " + m); } },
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
                if (!left.has(component)) left.set(component, new Map());
                const m = { area, component, props, els: new Map(), kept: left.get(component), on: true };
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

    const node = (tag) => (p) => h(tag, { className: "kit-" + tag, end: p.end, disabled: p.disabled, onClick: p.onSelect && !p.disabled ? () => p.onSelect(p.userData) : undefined },
        ...[p.over, p.text, p.label, p.name, p.title, p.end, p.stateText].filter((x) => x !== undefined), p.children);
    const Kit = { cls: (...a) => a.filter(Boolean).join(" "), PlayerName: node("name"), Title: node("title"), Button: node("button"), Row: node("row"), Rule: node("rule"), Icon: node("icon"), TeamMark: node("mark") };
    Kit.h = h;
    Kit.ready = () => Promise.resolve(true);
    Kit.Panel = (p) => h("div", { className: p.className, ref: p.elRef, end: p.onClose }, p.title, p.sub, p.end, p.children);
    Kit.IconButton = (p) => h("div", { className: p.className, ref: p.elRef, style: p.style, onClick: p.onSelect, count: p.count, icon: p.icon }, p.count || null);
    const GONE = " f1m-mo-gone";
    const show = (el) => { if (el) el.className = el.className.replace(GONE, ""); };
    const entered = [];
    const Motion = {
        enter(el) { show(el); if (el) entered.push(el); }, stop: show, sound: (k) => played.push(k),
        leave(el) { if (el) el.className += GONE; return Promise.resolve(true); },
    };
    let made = null;
    const place = placeIn({ document });
    vm.runInNewContext(source, {
        define: (_d, f) => { made = f(Kit, Motion, place, clockIn()); }, document, Promise, Array, JSON,
        Date: class extends Date { constructor(...a) { super(...(a.length ? a : [clock])); } static now() { return clock; } },
        window: {
            addEventListener(n, f) { (windowListeners[n] ||= []).push(f); },
            removeEventListener(n, f) { windowListeners[n] = windowListeners[n].filter((x) => x !== f); },
        },
    });

    const find = (n, cls, out = []) => {
        if (!n || n.text !== undefined) return out;
        if ((" " + (n.props.className || "") + " ").includes(" " + cls + " ")) out.push(n);
        n.kids.forEach((k) => find(k, cls, out));
        return out;
    };
    const p = {
        chat: made, place, std, store, act, document, gameInput, modules, bus, where, saved, sent, reply, played, logged, entered, mounts, windowListeners, watchers, timers,
        get reads() { return reads; },
        set(next) { state = { ...state, ...next }; watchers.slice().forEach((w) => w.fn(w.select(state))); },
        lines(...ls) { p.set({ chat: { lines: ls, ready: true, error: null, send_error: null } }); },
        area: (a) => mounts.find((m) => (a === "feed" ? m.component.name === "Feed" : m.area === a)) || null,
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

const press = (p, name) => { const e = [p.blocks(name, true)]; e.push(p.blocks(name, false)); return e; };
// The ways one press of Enter can reach the page. "key" is what a browser does; the game's own field knows "button" too.
const ENTER = {
    "the page's key alone": async (p) => { p.key("keydown", 13); p.key("keyup", 13); },
    "the page's key without a number": async (p) => { p.key("keydown", 0, { key: "Enter" }); p.key("keyup", 0, { key: "Enter" }); },
    "the number pad": async (p) => { p.key("keydown", 0, { code: "NumpadEnter" }); p.key("keyup", 0, { code: "NumpadEnter" }); },
    "the game's button alone": async (p) => { press(p, "UI_Select"); },
    "the game's button, and only the key coming up": async (p) => { p.blocks("UI_Select"); await p.wait(80); p.key("keyup", 13); },
    "the key coming up alone": async (p) => { p.key("keyup", 13); },
    "the key, then the button": async (p) => { p.key("keydown", 13); await p.wait(17); p.blocks("UI_Select"); p.key("keyup", 13); p.blocks("UI_Select", false); },
    "the button, then the key": async (p) => { p.blocks("UI_Select"); await p.wait(17); p.key("keydown", 13); p.key("keyup", 13); p.blocks("UI_Select", false); },
    "the field's own event alone": async (p) => { p.document.activeElement.handlers.onKeyDown({ keyCode: 13, target: p.document.activeElement, stopPropagation() {}, stopImmediatePropagation() {}, preventDefault() {} }); },
    "a held key": async (p) => { p.key("keydown", 13); for (let i = 0; i < 5; i++) { await p.wait(100); p.key("keydown", 13, { repeat: true }); } p.key("keyup", 13); },
};
for (const [way, enter] of Object.entries(ENTER))
    test("Enter sends once by " + way, async () => {
        for (const ok of [true, false]) {
            const p = await started();
            await pressT(p);
            p.reply.value = ok ? { ok } : { ok, reason: "No." };
            p.write("hello");
            await enter(p);
            await p.wait(400);
            assert.deepEqual(p.sent, ["hello"]);
            assert.equal(p.document.activeElement.value, ok ? "" : "hello");
            p.write("again");
            await enter(p);
            await p.wait(400);
            assert.deepEqual(p.sent, ["hello", "again"], "and the next message too");
            assert.equal(p.logged.filter((m) => /Enter came/.test(m)).length, 1);
        }
    });

test("Enter by the game's button closes the row in a session, and the game never gets it", async () => {
    const p = await started({ screen: "weekend", view: "RaceWeekend" });
    await pressT(p);
    p.write("box");
    assert.deepEqual(press(p, "UI_Select"), [true, true]);
    await p.wait(400);
    assert.deepEqual(p.sent, ["box"]);
    assert.equal(p.find("feed", "mp-chat-input").length, 0);
});

test("Enter that is not for the field sends nothing", async () => {
    const p = await started();
    p.chat.open();
    p.key("keydown", 13);
    p.key("keyup", 13);
    press(p, "UI_Select");
    await p.wait(400);
    await pressT(p);
    p.write("\u304b");
    p.key("keydown", 229, { key: "Process", code: "Enter", isComposing: true });
    p.key("keyup", 13, { key: "Enter" });
    await p.wait(400);
    assert.deepEqual(p.sent, []);
});

test("Enter that settles a word sends nothing, also when the game's button comes first or last", async () => {
    const p = await started();
    await pressT(p);
    p.write("\u304b");
    p.key("compositionstart", 0);
    p.blocks("UI_Select");
    await p.wait(17);
    p.key("keydown", 229, { key: "Process", code: "Enter" });
    p.key("compositionend", 0);
    p.blocks("UI_Select");
    await p.wait(50);
    p.key("keyup", 13);
    p.blocks("UI_Select", false);
    await p.wait(400);
    assert.deepEqual(p.sent, []);
    p.key("keyup", 13);
    await p.wait(400);
    assert.deepEqual(p.sent, ["\u304b"], "the next Enter sends, even as a key coming up alone");
});

test("after a controller's button the key coming up alone still sends", async () => {
    const p = await started();
    await pressT(p);
    p.write("one");
    press(p, "UI_Select");
    await p.wait(700);
    p.write("two");
    p.key("keyup", 13);
    await p.wait(100);
    assert.deepEqual(p.sent, ["one", "two"]);
});

test("one button told of twice in a frame picks one phrase", async () => {
    const p = await started();
    await pressT(p);
    p.blocks("UI_Down");
    p.blocks("UI_Down");
    await p.wait(100);
    assert.equal(p.find("screen", "mp-chat-phrase").findIndex((n) => n.props.className.includes("mp-chat-phrase-on")), 0);
});

test("the arrows pick a phrase once by either way, and the game's W and S only type", async () => {
    const p = await started();
    await pressT(p);
    const on = () => p.find("screen", "mp-chat-phrase").findIndex((n) => n.props.className.includes("mp-chat-phrase-on"));
    p.key("keydown", 40);
    p.blocks("UI_Down");
    await p.wait(100);
    assert.equal(on(), 0);
    await p.wait(400);
    press(p, "UI_Down");
    await p.wait(100);
    assert.equal(on(), 1);
    await p.wait(400);
    p.blocks("UI_Up");
    p.write("w");
    await p.wait(100);
    assert.equal(on(), -1);
});

test("the Send button sends by mouse, in the panel and in a session", async () => {
    for (const at of [{ area: "screen" }, { area: "feed", opts: { screen: "weekend", view: "RaceWeekend" } }]) {
        const p = await started(at.opts);
        await pressT(p);
        const button = () => p.find(at.area, "mp-chat-write")[0].kids.find((k) => text(k) === "Send");
        assert.equal(button().props.onClick, undefined, "nothing to send yet");
        p.write("hello");
        // The mouse takes the focus from the field before the button acts.
        (p.windowListeners.mousedown || []).forEach((f) => f({ target: { className: "SimpleButton_root", parentNode: { className: "mp-chat", parentNode: null } } }));
        p.document.activeElement.blur();
        assert.ok(p.find(at.area, "mp-chat-input").length, "the row stays for the click");
        button().props.onClick();
        await p.wait(300);
        assert.deepEqual(p.sent, ["hello"]);
        assert.equal(p.find(at.area, "mp-chat-input").length, at.area === "screen" ? 1 : 0);
        assert.deepEqual(p.played.filter((x) => String(x).startsWith("WARN")), []);
    }
});

test("the note under the field says what works right now", async () => {
    const p = await started();
    p.chat.open();
    assert.match(p.text("screen"), /press T/);
    await pressT(p);
    assert.match(p.text("screen"), /Enter sends/);
});

test("the time of a message follows the launcher's word, also when it comes later", async () => {
    const p = await started({ options: { utc_offset: 0 } });
    p.lines(line("Alex", "hi"));
    p.chat.open();
    const shown = (minutes) => new Date(NOW + minutes * 60000).toISOString().slice(11, 16);
    assert.ok(p.text("screen").includes(shown(0)));
    p.std.setOption("utc_offset", 390);
    p.bus.option({ key: "utc_offset", value: 390 });
    assert.ok(p.text("screen").includes(shown(390)));
});

test("a session shows new lines only: no old, system or muted ones, and they go by themselves", async () => {
    const p = await started({ screen: "weekend", view: "RaceWeekend", options: { chat_muted: '[{"id":"m3","name":"Sam"}]' } });
    const old = line("Alex", "from before");
    p.lines(old);
    assert.equal(p.area("feed"), null);
    p.lines(old, line("Alex", "box now"), line("Sam", "muted words"), line("", "Sam left", { system: "left" }));
    assert.match(p.text("feed"), /box now/);
    assert.doesNotMatch(p.text("feed"), /from before|muted words|Sam left/);
    assert.deepEqual(p.played, ["join"]);
    assert.equal(p.blocks("UI_Cancel"), false, "a line on screen takes no keys");
    await p.wait(9500);
    assert.equal(p.area("feed"), null);
    assert.equal(p.chat.unread(), 1);
});

test("over a page of the game no message is shown, the button counts it, and T opens the panel", async () => {
    const p = await started({ screen: "weekend", view: "RaceWeekend" });
    let open = false;
    const look = p.document.querySelector;
    p.document.querySelector = (what) => (what.includes(".StrategyView_root") ? (open ? {} : null) : look(what));
    const first = line("Alex", "one");
    p.lines(first);
    p.lines(first, line("Alex", "two"));
    assert.match(p.text("feed"), /two/);
    open = true;
    p.bus.poll();
    await p.wait(400);
    assert.equal(p.area("feed"), null, "what was there goes");
    p.lines(first, line("Alex", "two"), line("Alex", "three"));
    await p.wait(100);
    assert.equal(p.area("feed"), null);
    assert.ok(p.chat.unread() > 0);
    await pressT(p);
    assert.equal(p.area("feed"), null);
    assert.equal(p.find("screen", "mp-chat-panel-race").length, 1);
});

test("the race control panel and the chat are never open together", async () => {
    const p = await started({ screen: "weekend", view: "RaceWeekend" });
    let closed = 0;
    p.place.panel("race", () => { closed++; });
    await pressT(p);
    assert.equal(closed, 1);
    assert.ok(p.find("feed", "mp-chat-input").length);
    p.place.opening("race");
    await p.wait(400);
    assert.equal(p.area("feed"), null);
    p.chat.open();
    assert.equal(closed, 2);
    p.place.opening("race");
    await p.wait(400);
    assert.equal(p.area("screen"), null);
    p.stop();
    p.place.opening("race");
});

test("in a session T, arrow down and Enter answer with a phrase and give the keys back at once", async () => {
    const p = await started({ screen: "weekend", view: "RaceWeekend" });
    p.lines(line("Alex", "all set?"));
    await pressT(p);
    assert.ok(p.find("feed", "mp-chat-input").length);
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
    assert.equal(p.find("feed", "mp-chat-input").length, 0);
});

test("the typing row of a session ends with the newest message, and cuts long ones short", async () => {
    const p = await started({ screen: "weekend", view: "RaceWeekend" });
    p.lines(line("Alex", "oldest"), line("Sam", "rain ".repeat(50)), line("Alex", "box now"), line("Sam", "newest"));
    await pressT(p);
    const recent = text(p.find("feed", "mp-chat-recent")[0]);
    assert.doesNotMatch(recent, /oldest/);
    assert.match(recent, /rain \S*\u2026.*box now.*newest$/);
    assert.ok(recent.length < 200);
});

test("the field shows that it has the keys when the page is not told of its focus", async () => {
    const p = await started({ screen: "weekend", view: "RaceWeekend" });
    p.lines(line("Alex", "one"));
    p.chat.open();
    const input = p.document.querySelector(".mp-chat-input");
    input.focus = () => { p.document.activeElement = input; };
    await pressT(p);
    assert.equal(p.document.activeElement, input);
    assert.equal(p.find("screen", "mp-chat-field-on").length, 1);
    assert.match(p.text("screen"), /Enter sends, Esc leaves/);
});

test("the switches are kept in this PC's options and hide what they should", async () => {
    const p = await started({ screen: "weekend", view: "RaceWeekend" });
    const first = line("Alex", "one");
    p.lines(first);
    p.chat.open("mute");
    const rows = p.find("screen", "kit-row");
    assert.equal(p.find("screen", "mp-chat-composer").length, 0, "the settings stand instead of the messages");
    assert.equal(rows.length, 3);
    assert.ok(rows.every((r) => r.props.end === undefined), "kit's row takes no clicks on its end part");
    rows[2].props.onClick();
    rows[0].props.onClick();
    assert.equal(p.saved.chat_live, false);
    assert.deepEqual(JSON.parse(p.saved.chat_muted), [{ id: "m2", name: "Alex" }]);
    p.chat.close();
    p.lines(first, line("Alex", "two"), line("Sam", "three"));
    assert.equal(p.area("feed"), null);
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
    assert.equal(p.area("feed"), null);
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

test("a session shows the last three lines that came", async () => {
    const p = await started({ screen: "weekend", view: "RaceWeekend" });
    p.lines();
    p.lines(...["first", "second", "third", "fourth"].map((n) => line("Alex", n + " words")));
    assert.equal(p.find("feed", "mp-chat-passing").length, 3);
    assert.match(p.text("feed"), /second words.*third words.*fourth words/);
    assert.doesNotMatch(p.text("feed"), /first/);
    assert.equal(p.chat.unread(), 4, "the other one still counts");
});

test("a session line with a long word is cut early enough to show that it goes on", async () => {
    const p = await started({ screen: "weekend", view: "RaceWeekend" });
    p.lines();
    p.lines(line("Alex", "W".repeat(60) + " and more words that follow after it"));
    assert.match(p.text("feed"), /\u2026/);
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
    assert.equal(p.find("feed", "mp-chat-input").length, 0);
    p.bus.option({ key: "chat_send", value: true });
    await pressT(p);
    assert.equal(p.document.activeElement?.tag, "input");
});

// The page as the browser lays it out: the entry stands at the stylesheet's place until its own style says another.
// again() is what the game's Preact does when the player leaves the career's home and comes back: another element, or
// the same one with its style cleared, and nobody is told.
function bar(p, { rem = 18, from = 0 } = {}) {
    const cog = { left: from + 860, width: Math.round(rem * 2.3333), there: true };
    const make = () => ({
        style: {},
        get offsetLeft() { return this.style.left ? parseInt(this.style.left, 10) : Math.round(54.5 * rem); },
        getBoundingClientRect() { return { left: this.offsetLeft, right: this.offsetLeft + cog.width, width: cog.width }; },
    });
    let el = make();
    p.document.querySelector = (q) => {
        if (q.includes("MainNavigationBar_settingsButton"))
            return cog.there ? { getBoundingClientRect: () => ({ left: cog.left, right: cog.left + cog.width, width: cog.width }) } : null;
        return q === ".mp-chat-entry-hub" ? el : null;
    };
    return {
        cog, get left() { return el.offsetLeft; }, get beside() { return Math.round(cog.left + cog.width * 1.35); },
        again(same) { if (same) el.style = {}; else el = make(); }, away() { el = null; },
    };
}
const near = (b) => assert.ok(Math.abs(b.left - b.beside) <= 1 && b.left >= b.cog.left + b.cog.width, `the entry at ${b.left}, the cog at ${b.cog.left}-${b.cog.left + b.cog.width}`);

for (const [name, rem, from] of [["1280x720", 12, 0], ["1920x1080", 18, 0], ["2560x1440", 24, 0], ["3440x1440", 24, 440], ["3840x2160", 36, 0]])
    test(`the hub entry follows the game's cog when a tab is added, ${name}`, async () => {
        const p = await started();
        const b = bar(p, { rem, from });
        await p.wait(1000);
        near(b);
        b.cog.left += Math.round(rem * 3.4444);
        await p.wait(1000);
        near(b);
    });

for (const same of [false, true])
    test(`the hub entry still follows the cog after the career's home was left and opened again, ${same ? "same" : "other"} element`, async () => {
        const p = await started();
        const b = bar(p);
        await p.wait(1000);
        b.away();
        await p.wait(1000);
        b.again(false);
        await p.wait(1000);
        near(b);
        b.again(same);
        b.cog.left = 922;
        await p.wait(1000);
        near(b);
        b.cog.there = false;
        await p.wait(1000);
        b.cog.there = true;
        b.cog.left = 1100;
        await p.wait(1000);
        near(b);
    });

test("the hub entry stands beside the cog as soon as it is drawn", async () => {
    const p = await started();
    const b = bar(p, { rem: 24, from: 440 });
    await p.wait(500);
    b.again(false);
    p.lines(line("Alex", "hi"));
    await p.wait(1);
    near(b);
});

// The game's home is 102.2222rem wide in the middle of the screen, its right column ends there. The panel's own place is
// 2.2222rem from the screen's edge.
// `unlaid`: how often a new panel still measures 0. `late`: a margin reaches the measured place only a frame later.
function home(p, width, rem, { unlaid = 0, late = false } = {}) {
    const size = { width, rem, there: true, unlaid };
    const usual = p.document.querySelector;
    const margin = (el) => parseFloat(el.style.marginRight) || 0;
    p.document.querySelector = (q) => {
        if (q.includes("DashboardEventPanel_root")) {
            const right = size.width / 2 + 51.1111 * size.rem;
            return size.there ? { getBoundingClientRect: () => ({ right, width: 33.3333 * size.rem }) } : null;
        }
        const el = usual(q);
        if (el && q === ".mp-chat-panel")
            el.getBoundingClientRect = () => {
                if (size.unlaid-- > 0) return { right: 0, width: 0 };
                return { right: size.width - 2.2222 * size.rem - (late ? el.laid || 0 : margin(el)), width: 33.3333 * size.rem };
            };
        return el;
    };
    const frame = () => {
        const el = usual(".mp-chat-panel");
        if (el) el.laid = margin(el);
        p.std.after(16, frame);
    };
    if (late) p.std.after(16, frame);
    return size;
}
const panelMargin = (p) => p.document.querySelector(".mp-chat-panel").style.marginRight || "";

for (const [name, width, rem, moved] of [["1280x720", 1280, 12, ""], ["1280x800", 1280, 13.3333, ""], ["1920x1080", 1920, 18, ""], ["2560x1440", 2560, 24, ""], ["2560x1080", 2560, 18, "320px"], ["3440x1440", 3440, 24, "440px"]])
    for (const late of [false, true])
        test(`the open chat at home ${moved ? "stands on the game's right column" : "keeps its place"}, ${name}${late ? ", layout a frame late" : ""}`, async () => {
            const p = await started();
            home(p, width, rem, { late });
            for (let n = 1; n <= 3; n++) {
                p.chat.open();
                await p.wait(300);
                assert.equal(panelMargin(p), moved, `opening ${n}`);
                p.chat.close();
                await p.wait(1000);
            }
        });

test("the open chat waits for the game's layout before it goes to the home's right column", async () => {
    const p = await started();
    home(p, 3440, 24, { unlaid: 3 });
    p.chat.open();
    await p.wait(80);
    assert.equal(panelMargin(p), "440px", "while it comes in");
    await p.wait(300);
    assert.equal(panelMargin(p), "440px");
});

test("a panel that is never laid out is not measured for ever", async () => {
    const p = await started();
    const size = home(p, 3440, 24, { unlaid: 1000 });
    p.chat.open();
    await p.wait(1000);
    const left = size.unlaid;
    assert.ok(left > 980);
    await p.wait(5000);
    assert.equal(size.unlaid, left);
    assert.equal(panelMargin(p), "");
});

test("the open chat stays on the home's right column when the window changes and the layout comes a frame late", async () => {
    const p = await started();
    const size = home(p, 3440, 24, { late: true });
    const resize = async () => { p.windowListeners.resize.forEach((f) => f({})); await p.wait(300); };
    p.chat.open();
    await p.wait(300);
    await resize();
    assert.equal(panelMargin(p), "440px", "same size");
    Object.assign(size, { width: 1920, rem: 18 });
    await resize();
    assert.equal(panelMargin(p), "", "to 16:9");
    Object.assign(size, { width: 2560, rem: 18 });
    await resize();
    assert.equal(panelMargin(p), "320px", "to 21:9");
});

test("a chat closed before it was measured is left alone", async () => {
    const p = await started();
    home(p, 3440, 24, { unlaid: 3 });
    p.chat.open();
    const el = p.document.querySelector(".mp-chat-panel");
    p.chat.close();
    await p.wait(1000);
    assert.equal(el.style.marginRight, undefined);
    assert.deepEqual(p.played.filter((x) => x.startsWith("WARN")), []);
});

test("the open chat keeps its own place on pages without the home's column", async () => {
    const p = await started();
    home(p, 3440, 24).there = false;
    p.chat.open();
    await p.wait(300);
    assert.equal(panelMargin(p), "");
});

for (const session of [false, true])
    test(`the panel is as good the third time as the first, ${session ? "in a session" : "in the career"}`, async () => {
        const p = await started(session ? { screen: "weekend", view: "RaceWeekend" } : {});
        p.lines(line("Alex", "one"), line("Sam", "two"));
        for (let n = 1; n <= 3; n++) {
            const before = p.entered.length;
            p.chat.open();
            await p.wait(100);
            const panel = p.document.querySelector(".mp-chat-panel");
            assert.doesNotMatch(panel.className, /gone/, `opening ${n} is visible`);
            assert.ok(p.entered.slice(before).includes(panel), `opening ${n} comes in with its animation`);
            const box = p.document.querySelector(".mp-chat-box");
            assert.equal(box.scrollTop, 500, `opening ${n} shows the newest line`);
            const cog = () => p.document.querySelector(".mp-chat-settings").handlers.onClick;
            cog()();
            const list = p.document.querySelector(".mp-chat-list");
            list.scrollTop = 0;
            list.handlers.onWheel({ deltaY: 1 });
            assert.ok(list.scrollTop > 0, `the players can be scrolled in opening ${n}`);
            cog()();
            await pressT(p);
            assert.equal(p.document.activeElement?.tag, "input", `T goes to the field in opening ${n}`);
            assert.equal(p.document.activeElement.value, "");
            p.write("hi " + n);
            p.key("keydown", 13);
            await p.wait(400);
            assert.equal(p.sent.at(-1), "hi " + n);
            p.chat.close();
            assert.equal(p.document.activeElement, null);
            await p.wait(400);
            assert.equal(p.area("screen"), null);
            box.scrollTop = 0;
        }
    });

test("the panel opened again while it goes out is one panel, and stays", async () => {
    const p = await started();
    p.chat.open();
    await p.wait(100);
    p.chat.close();
    p.chat.open();
    assert.equal(p.mounts.filter((m) => m.area === "screen").length, 1);
    await p.wait(2000);
    assert.equal(p.mounts.filter((m) => m.area === "screen").length, 1);
    assert.doesNotMatch(p.document.querySelector(".mp-chat-panel").className, /gone/);
});

test("the quick line has an empty field again after a message was sent, and keeps one that wasn't", async () => {
    const p = await started({ screen: "weekend", view: "RaceWeekend" });
    for (const n of [1, 2, 3]) {
        await pressT(p);
        assert.equal(p.document.activeElement?.value, "", "opening " + n);
        p.write("quick " + n);
        p.key("keydown", 13);
        await p.wait(1000);
        assert.equal(p.sent.at(-1), "quick " + n);
        assert.equal(p.document.activeElement, null);
    }
    await pressT(p);
    p.write("half a line");
    p.key("keydown", 27);
    p.key("keyup", 27);
    await p.wait(1000);
    p.chat.open();
    await p.wait(100);
    assert.equal(p.document.querySelector(".mp-chat-input").value, "half a line");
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

test("no message passes by while the race control panel is open", async () => {
    const p = await started({ screen: "weekend", view: "RaceWeekend" });
    let ruling = true;
    const look = p.document.querySelector;
    p.document.querySelector = (what) => (what.includes(".mp-rc-panel") ? (ruling ? {} : null) : look(what));
    const first = line("Alex", "one");
    p.lines(); p.lines(first);
    assert.equal(p.area("feed"), null);
    ruling = false;
    p.lines(first, line("Alex", "two"));
    assert.match(p.text("feed"), /two/);
});

test("the chat button in a session opens the column with the field ready, and Enter gives the race its keys back", async () => {
    const p = await started({ screen: "weekend", view: "RaceWeekend" });
    p.lines(line("Alex", "hi"));
    p.find("weekend", "mp-chat-entry")[0].props.onClick();
    await p.wait(400);
    assert.equal(p.document.activeElement?.tag, "input");
    assert.equal(p.blocks(), true, "the game gets no key while the player types");
    p.write("on my way");
    p.key("keydown", 13); p.key("keyup", 13);
    await p.wait(400);
    assert.deepEqual(p.sent, ["on my way"]);
    assert.equal(p.document.activeElement, null);
    assert.equal(p.blocks(), false);
    assert.equal(p.find("screen", "mp-chat-panel-race").length, 1, "it stays open to read the answer");
    p.find("screen", "mp-chat-field")[0].props.onMouseDown({});
    await p.wait(100);
    assert.equal(p.document.activeElement?.tag, "input", "a click anywhere in the field writes");
    p.key("keydown", 27); p.key("keyup", 27);
    await p.wait(400);
    assert.equal(p.document.activeElement, null);
});

test("a message at the career's home is told once beside the button, and goes by itself or when the chat opens", async () => {
    const p = await started();
    const heard = () => p.mounts.flatMap((m) => [...m.els.values()]).filter((el) => /mp-chat-heard( |$)/.test(el.className)).length;
    const first = line("Alex", "old");
    p.lines(first);
    assert.equal(heard(), 0);
    const mine = line("Me", "my own", { member: "m1" });
    p.lines(first, mine);
    assert.equal(heard(), 0);
    const second = line("Alex", "are you there?");
    p.lines(first, mine, second);
    assert.equal(heard(), 1);
    await p.wait(9500);
    assert.equal(heard(), 0);
    p.lines(first, mine, second, line("Alex", "hello?"));
    assert.equal(heard(), 1);
    p.chat.open();
    assert.equal(heard(), 0);
});
