// A small stand-in for the game's page: just enough DOM, clock, Preact and std to mount a screen module and count what
// it leaves behind. UI_RULES_PREACT may point at a real preact.js to use instead of the small one.
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";

const EVENTS = ["onClick", "onMouseDown", "onMouseEnter", "onMouseLeave", "onLoad", "onFocus", "onBlur", "onChange", "onInput", "onKeyDown", "onKeyUp",
    "onMouseMove", "onMouseOut", "onMouseOver", "onMouseUp", "onSelect", "onScroll", "onWheel", "onAnimationStart", "onAnimationEnd", "onAnimationIteration", "onTransitionEnd"];

function createDom(count) {
    class Target {
        constructor() { this.heard = new Map(); }
        addEventListener(type, fn, how) {
            const key = type + (how === true || (how && how.capture) ? "!" : "");
            if (!this.heard.has(key))
                this.heard.set(key, new Set());
            this.heard.get(key).add(fn);
        }
        removeEventListener(type, fn, how) {
            const set = this.heard.get(type + (how === true || (how && how.capture) ? "!" : ""));
            if (set)
                set.delete(fn);
        }
        dispatchEvent(e) {
            [...(this.heard.get(e.type) || []), ...(this.heard.get(e.type + "!") || [])].forEach((fn) => fn.call(this, e));
            return true;
        }
        listeners() { return [...this.heard.values()].reduce((n, s) => n + s.size, 0); }
    }
    class Node extends Target {
        constructor() { super(); this.parentNode = null; this.childNodes = []; }
        get firstChild() { return this.childNodes[0] || null; }
        get lastChild() { return this.childNodes[this.childNodes.length - 1] || null; }
        get nextSibling() { const c = this.parentNode && this.parentNode.childNodes; return (c && c[c.indexOf(this) + 1]) || null; }
        get previousSibling() { const c = this.parentNode && this.parentNode.childNodes; return (c && c[c.indexOf(this) - 1]) || null; }
        get parentElement() { return this.parentNode; }
        get isConnected() { let n = this; while (n.parentNode) n = n.parentNode; return n === document.documentElement; }
        insertBefore(node, before) {
            if (node.parentNode)
                node.parentNode.removeChild(node);
            const at = before ? this.childNodes.indexOf(before) : this.childNodes.length;
            if (at < 0)
                throw new Error("insertBefore: not a child");
            this.childNodes.splice(at, 0, node);
            node.parentNode = this;
            return node;
        }
        appendChild(node) { return this.insertBefore(node, null); }
        removeChild(node) {
            const at = this.childNodes.indexOf(node);
            if (at < 0)
                throw new Error("removeChild: not a child");
            this.childNodes.splice(at, 1);
            node.parentNode = null;
            return node;
        }
        replaceChild(node, old) { this.insertBefore(node, old); return this.removeChild(old); }
        remove() { if (this.parentNode) this.parentNode.removeChild(this); }
        contains(node) { while (node) { if (node === this) return true; node = node.parentNode; } return false; }
        get textContent() { return this.childNodes.map((c) => c.textContent).join(""); }
        set textContent(v) { this.childNodes.slice().forEach((c) => this.removeChild(c)); if (v !== "" && v !== null) this.appendChild(new Text(String(v))); }
    }
    class Text extends Node {
        constructor(v) { super(); this.nodeValue = String(v); this.nodeType = 3; }
        splitText() { }
        get textContent() { return String(this.nodeValue); }
        set textContent(v) { this.nodeValue = String(v); }
    }
    function styleOf() {
        const own = {};
        Object.defineProperties(own, {
            setProperty: { value: (k, v) => { own[k] = String(v); } },
            getPropertyValue: { value: (k) => own[k] || "" },
            removeProperty: { value: (k) => { delete own[k]; } },
            cssText: { get: () => Object.keys(own).map((k) => k + ":" + own[k]).join(";"), set: () => { Object.keys(own).forEach((k) => { delete own[k]; }); } },
        });
        return own;
    }
    class Element extends Node {
        constructor(tag) {
            super();
            this.nodeType = 1;
            this.tagName = tag.toUpperCase();
            this.className = "";
            this.id = "";
            this.attributes = {};
            this.style = styleOf();
            this.dataset = {};
            this.scrollTop = 0;
            this.src = "";
            this.title = "";
            this.value = "";
            const el = this;
            const names = () => String(el.className).split(/\s+/).filter(Boolean);
            this.classList = {
                add: (...c) => { el.className = [...new Set([...names(), ...c])].join(" "); },
                remove: (...c) => { el.className = names().filter((x) => !c.includes(x)).join(" "); },
                contains: (c) => names().includes(c),
                toggle: (c, on) => { const want = on === undefined ? !names().includes(c) : on; el.classList[want ? "add" : "remove"](c); return want; },
            };
        }
        get children() { return this.childNodes.filter((c) => c.nodeType === 1); }
        setAttribute(k, v) { if (k === "class") this.className = String(v); else if (k === "id") this.id = String(v); else this.attributes[k] = String(v); }
        getAttribute(k) { return k === "class" ? this.className : k === "id" ? this.id : k in this.attributes ? this.attributes[k] : null; }
        removeAttribute(k) { delete this.attributes[k]; }
        hasAttribute(k) { return k in this.attributes; }
        getBoundingClientRect() { count.layout++; return { left: 100, top: 100, right: 300, bottom: 130, width: 200, height: 30, x: 100, y: 100 }; }
        get offsetWidth() { count.layout++; return 200; }
        get offsetHeight() { count.layout++; return 30; }
        get clientWidth() { count.layout++; return 200; }
        get clientHeight() { count.layout++; return 30; }
        get scrollHeight() { count.layout++; return 30; }
        get scrollWidth() { count.layout++; return 200; }
        get offsetTop() { count.layout++; return 0; }
        get offsetLeft() { count.layout++; return 0; }
        get offsetParent() { return this.parentNode; }
        set innerHTML(v) { this.textContent = ""; if (v) count.html++; }
        get innerHTML() { return ""; }
        focus() { document.activeElement = this; }
        blur() { document.activeElement = document.body; }
        click() { this.dispatchEvent({ type: "click", target: this, stopPropagation() { }, preventDefault() { } }); }
        matches(selector) {
            return selector.split(",").some((one) => {
                const parts = one.trim().replace(/\s*>\s*/g, " ").split(/\s+/);
                const fits = (el, s) => (s.match(/[.#]?[\w-]+|\*/g) || []).every((p) => p === "*" || (p[0] === "." ? el.classList.contains(p.slice(1)) : p[0] === "#" ? el.id === p.slice(1) : el.tagName === p.toUpperCase()));
                if (!fits(this, parts.pop()))
                    return false;
                let up = this.parentNode;
                while (parts.length) {
                    while (up && !(up.classList && fits(up, parts[parts.length - 1])))
                        up = up.parentNode;
                    if (!up)
                        return false;
                    parts.pop();
                    up = up.parentNode;
                }
                return true;
            });
        }
        closest(s) { let n = this; while (n && n.matches) { if (n.matches(s)) return n; n = n.parentNode; } return null; }
        all() { return this.children.flatMap((c) => [c, ...c.all()]); }
        querySelectorAll(s) { return this.all().filter((e) => e.matches(s)); }
        querySelector(s) { return this.querySelectorAll(s)[0] || null; }
        getElementsByClassName(c) { return this.querySelectorAll("." + c); }
    }
    const document = new Element("#document");
    document.documentElement = new Element("html");
    document.documentElement.parentNode = null;
    document.head = document.documentElement.appendChild(new Element("head"));
    document.body = document.documentElement.appendChild(new Element("body"));
    document.activeElement = document.body;
    document.createElement = (t) => new Element(t);
    document.createElementNS = (_ns, t) => new Element(t);
    document.createTextNode = (v) => new Text(v);
    document.createDocumentFragment = () => new Element("fragment");
    document.getElementById = (id) => document.documentElement.all().find((e) => e.id === id) || null;
    document.querySelectorAll = (s) => document.documentElement.querySelectorAll(s);
    document.querySelector = (s) => document.documentElement.querySelector(s);
    return { document, Target };
}

function createPreact(document) {
    class Component {
        constructor(props) { this.props = props; this.state = {}; }
        setState(s) { this.state = Object.assign({}, this.state, s); this.forceUpdate(); }
        forceUpdate() { if (this.live) draw(this); }
        render() { return null; }
    }
    const h = (nodeName, attributes, ...rest) => {
        const children = [];
        const flat = (c) => { if (Array.isArray(c)) c.forEach(flat); else children.push(typeof c === "boolean" || c === undefined ? null : c); };
        rest.forEach(flat);
        return { nodeName, attributes: attributes || undefined, children, key: attributes ? attributes.key : undefined };
    };
    const plain = (v) => v === null || v === undefined || typeof v !== "object";
    const propsOf = (v) => {
        const p = Object.assign({}, v.nodeName.defaultProps, v.attributes, { children: v.children });
        delete p.ref;
        delete p.key;
        return p;
    };
    function attributes(dom, next, prev) {
        Object.keys(Object.assign({}, prev, next)).forEach((k) => {
            const v = next[k];
            if (k === "key" || k === "children" || v === prev[k])
                return;
            if (k === "ref") {
                if (prev.ref) prev.ref(null);
                if (v) v(dom);
            }
            else if (k === "style") {
                dom.style.cssText = "";
                Object.assign(dom.style, v);
            }
            else if (EVENTS.includes(k)) {
                const type = k.slice(2).toLowerCase();
                if (prev[k]) dom.removeEventListener(type, prev[k]);
                if (v) dom.addEventListener(type, v);
            }
            else if (k in dom)
                dom[k] = v === null || v === undefined ? "" : v;
        });
    }
    function make(v) {
        if (Array.isArray(v))
            throw new Error("the game's Preact draws one element per component, not a list");
        if (plain(v))
            return { v, dom: document.createTextNode(v === null || v === undefined || typeof v === "boolean" ? "" : v) };
        const n = { v };
        if (typeof v.nodeName === "function") {
            const type = v.nodeName;
            const c = type.prototype && type.prototype.render ? new type(propsOf(v)) : Object.assign(new Component(propsOf(v)), { render(p, s) { return type.call(this, p, s); } });
            n.c = c;
            c.props = propsOf(v);
            c.node = n;
            if (c.componentWillMount) c.componentWillMount();
            n.child = make(c.render(c.props, c.state));
            c.live = true;
            c.base = n.dom = n.child.dom;
            if (v.attributes && v.attributes.ref) v.attributes.ref(c);
            if (c.componentDidMount) pending.push(c);
            return n;
        }
        n.dom = document.createElement(v.nodeName);
        n.kids = v.children.map((k) => { const kid = make(k); n.dom.appendChild(kid.dom); return kid; });
        attributes(n.dom, v.attributes || {}, {});
        return n;
    }
    function drop(n) {
        if (n.c) {
            if (n.c.componentWillUnmount) n.c.componentWillUnmount();
            n.c.live = false;
            drop(n.child);
        }
        else if (n.kids) {
            if (n.v.attributes && n.v.attributes.ref) n.v.attributes.ref(null);
            n.kids.forEach(drop);
        }
    }
    function patch(n, v) {
        const same = !plain(v) && !plain(n.v) && v.nodeName === n.v.nodeName && v.key === n.v.key;
        if (!same) {
            if (plain(v) && plain(n.v)) {
                const text = v === null || v === undefined ? "" : v;
                if (String(n.dom.nodeValue) !== String(text)) n.dom.nodeValue = String(text);
                n.v = v;
                return n;
            }
            const fresh = make(v);
            if (n.dom.parentNode) n.dom.parentNode.replaceChild(fresh.dom, n.dom);
            drop(n);
            return fresh;
        }
        const old = n.v;
        n.v = v;
        if (n.c) {
            const next = propsOf(v);
            if (n.c.componentWillReceiveProps) n.c.componentWillReceiveProps(next);
            const go = !n.c.shouldComponentUpdate || n.c.shouldComponentUpdate(next, n.c.state);
            n.c.props = next;
            if (go) draw(n.c);
            return n;
        }
        const pool = n.kids.slice();
        n.kids = v.children.map((k) => {
            const at = pool.findIndex((p) => (plain(k) ? plain(p.v) : !plain(p.v) && p.v.nodeName === k.nodeName && p.v.key === k.key));
            return at < 0 ? make(k) : patch(pool.splice(at, 1)[0], k);
        });
        pool.forEach((p) => { if (p.dom.parentNode === n.dom) n.dom.removeChild(p.dom); drop(p); });
        n.kids.forEach((k, i) => { if (n.dom.childNodes[i] !== k.dom) n.dom.insertBefore(k.dom, n.dom.childNodes[i] || null); });
        attributes(n.dom, v.attributes || {}, old.attributes || {});
        return n;
    }
    const pending = [];
    function draw(c) {
        const before = c.node.dom;
        c.node.child = patch(c.node.child, c.render(c.props, c.state));
        let n = c.node;
        c.base = n.dom = n.child.dom;
        if (before !== n.dom)
            c.moved = true;
        if (c.componentDidUpdate) c.componentDidUpdate(c.props, c.state);
        settle();
    }
    function settle() { while (pending.length) pending.shift().componentDidMount(); }
    return {
        h, Component, options: {},
        render(v, parent, merge) {
            const old = merge && merge.stageNode;
            const n = old ? patch(old, v) : make(v);
            n.dom.stageNode = n;
            if (n.dom.parentNode !== parent)
                parent.appendChild(n.dom);
            settle();
            return n.dom;
        },
    };
}

function realPreact(file, context) {
    let made = null;
    context.define = (_d, f) => {
        const exports = {};
        f(null, exports, { isCoherentPlayer: () => false }, {});
        made = exports;
    };
    vm.runInContext(fs.readFileSync(file, "utf8"), context);
    return made;
}

export function createStage(options) {
    const room = options.room || null;
    const count = { layout: 0, html: 0, fired: 0, frames: 0 };
    const { document, Target } = createDom(count);
    const errors = [];
    const start = ((room && room.now) || 1800000000) * 1000;
    let now = start;
    let serial = 0;
    const jobs = new Map();
    const handles = new Set();
    const mounts = new Set();
    const watchers = new Set();
    const modules = new Map();
    const signals = new Set();
    const guard = (what, fn) => { try { return fn(); } catch (e) { errors.push(what + ": " + ((e && e.stack && e.stack.split("\n").slice(0, 3).join(" ")) || e)); return undefined; } };
    const later = (kind, fn, ms, every) => { const id = ++serial; jobs.set(id, { kind, fn, at: now + Math.max(kind === "frame" ? 16 : 1, ms || 0), every: every ? Math.max(1, ms || 0) : 0 }); return id; };
    const cancel = (id) => { jobs.delete(id); };
    const handle = (kind, undo) => {
        const it = { kind, remove() { if (handles.delete(it) && undo) undo(); } };
        handles.add(it);
        return it;
    };

    const window = new Target();
    class FakeDate extends Date {
        constructor(...a) { super(...(a.length ? a : [now])); }
        static now() { return now; }
    }
    const context = vm.createContext(Object.assign(window, {
        window, document, console: { log() { }, warn() { }, error() { }, info() { } }, Date: FakeDate, Promise,
        innerWidth: 1280, innerHeight: 720, devicePixelRatio: 1, performance: { now: () => now - start },
        setTimeout: (fn, ms) => later("timeout", fn, ms), clearTimeout: cancel,
        setInterval: (fn, ms) => later("interval", fn, ms, true), clearInterval: cancel,
        requestAnimationFrame: (fn) => later("frame", fn, 16), cancelAnimationFrame: cancel,
        getComputedStyle: () => { count.layout++; return { getPropertyValue: () => "" }; },
    }));
    context.globalThis = context;
    const preact = process.env.UI_RULES_PREACT ? realPreact(process.env.UI_RULES_PREACT, context) : createPreact(document);

    const signal = () => {
        const heard = new Set();
        const s = { add: (f) => { heard.add(f); return s; }, remove: (f) => { heard.delete(f); }, has: (f) => heard.has(f), dispatch() { }, size: () => heard.size };
        signals.add(s);
        return s;
    };
    let subscribed = 0;
    const lists = [];
    // The game's own functions answer nothing; the ones that add or remove a listener are counted.
    const gameFunction = (name) => Object.assign(() => {
        if (/\.(?:add|watch|subscribe|register)\w*$/i.test(name)) subscribed++;
        if (/\.(?:remove|unwatch|unsubscribe|unregister)\w*$/i.test(name)) subscribed--;
        return undefined;
    }, { add: () => { subscribed++; }, remove: () => { subscribed--; } });
    function gameModule(id) {
        if (modules.has(id))
            return modules.get(id).proxy;
        const first = {};
        const values = {};
        const proxy = new Proxy(values, {
            get(_t, name) {
                if (typeof name !== "string" || name === "then" || name === "toJSON")
                    return undefined;
                if (name === "__esModule")
                    return true;
                if (!(name in values)) {
                    if (/^on[A-Z]/.test(name))
                        first[name] = values[name] = signal();
                    else if (/^[A-Z]\w*$/.test(name) && /component|screen|module|page|view/i.test(id)) {
                        const type = class extends preact.Component { render() { return preact.h("div", { className: name + "_root" }); } };
                        type.stock = Object.getOwnPropertyDescriptors(type.prototype);
                        first[name] = values[name] = type;
                    }
                    else if (/^(?:screens|items|entries|tabs|options)$/.test(name)) {
                        first[name] = values[name] = [];
                        lists.push([id + "." + name, first[name]]);
                    }
                    else if (/^[a-z]/.test(name) && name !== "default")
                        first[name] = values[name] = gameFunction(id + "." + name);
                    else
                        return undefined;
                }
                return values[name];
            },
            set(_t, name, v) { if (!(name in first)) first[name] = undefined; values[name] = v; return true; },
        });
        modules.set(id, { proxy, first, values });
        return proxy;
    }
    const patched = () => {
        const out = [];
        modules.forEach((m, id) => Object.keys(m.first).forEach((name) => {
            const was = m.first[name];
            if (m.values[name] !== was)
                out.push(id + "." + name);
            else if (was && was.stock) {
                const is = Object.getOwnPropertyDescriptors(was.prototype);
                [...new Set([...Object.keys(is), ...Object.keys(was.stock)])].forEach((k) => {
                    if (!is[k] || !was.stock[k] || is[k].value !== was.stock[k].value)
                        out.push(id + "." + name + ".prototype." + k);
                });
            }
        }));
        lists.forEach(([name, l]) => { if (l.length) out.push(name + " keeps " + l.length); });
        return out;
    };

    let screen = options.screen || (room && room.screen) || "hub";
    const viewOf = () => (screen === "mainmenu" ? "Frontend" : screen === "hub" ? "TeamManagement" : "RaceWeekend");
    const shows = (area) => {
        const base = area.split(".")[0];
        return base === "screen" || base === "menu" && screen === "mainmenu" || base === "hub" && screen === "hub" || base === "weekend" && screen === "weekend" || base === "raceweekend" && viewOf() === "RaceWeekend";
    };
    const heard = {};
    const say = (name, e) => (heard[name] || []).slice().forEach((fn) => guard("event " + name, () => fn(e)));
    const undraw = (m) => {
        if (!m.box)
            return;
        guard("unmount " + m.area, () => preact.render(preact.h("i", null), m.box, m.dom));
        m.box.remove();
        m.box = null;
        if (m.timer) cancel(m.timer);
        m.timer = null;
    };
    const draw = (m) => {
        if (m.box || !shows(m.area))
            return;
        m.box = document.createElement("div");
        m.box.className = "swofty-mount";
        document.body.appendChild(m.box);
        const paint = () => guard("draw " + m.area, () => { m.dom = preact.render(preact.h(m.type, Object.assign({}, m.props, { tick: m.tick++ })), m.box, m.dom); });
        m.paint = paint;
        paint();
        if (m.live)
            m.timer = later("redraw", paint, m.every, true);
    };
    const std = Object.freeze({
        version: "1.2.0", addon: Object.freeze({ id: "swofty.f1m-multiplayer", base: "" }), options: Object.freeze({ bridge: "http://127.0.0.1:1/x", chat_send: true }),
        option: (_k, fallback) => fallback, setOption() { },
        log: { info() { }, warn() { }, debug() { }, error: (...a) => errors.push(a.map(String).join(" ")) },
        preact, h: preact.h, url: (p) => "coui://" + p,
        css: () => handle("css"),
        race: (room && room.race) || { session: { stage: 0, kind: null, state: "none", inWeekend: false, inSession: false, flag: { type: 0 } }, cars: [], standings: [], player: null, car: () => null },
        native: { available: true, state: "ready", on: () => handle("native"), call: () => Promise.resolve({ status: "unavailable" }) },
        career: {}, flow: { onContinue: () => handle("flow"), state: () => Promise.resolve(null) }, tracks: {},
        gate: {},
        events: Object.freeze({
            on(name, fn) { (heard[name] = heard[name] || []).push(fn); return handle("event " + name, () => { heard[name] = heard[name].filter((x) => x !== fn); }); },
            once(name, fn) { const it = std.events.on(name, (e) => { it.remove(); fn(e); }); return it; },
        }),
        ui: Object.freeze({
            mount(area, type, props, o) {
                if (typeof type !== "function")
                    throw new TypeError("mount(" + area + "): the component is not a function or class");
                if (!/^(?:raceweekend|weekend|menu|hub|screen)(?:\.(?:top|bottom|left|right|center|top-left|top-right|bottom-left|bottom-right))?$/.test(area))
                    throw new Error("mount(): there is no slot " + area);
                const m = { area, type, props: Object.assign({ std }, props), live: !o || o.live !== false, every: (o && o.every) || 250, tick: 0 };
                mounts.add(m);
                draw(m);
                const it = handle("mount " + area, () => { mounts.delete(m); undraw(m); });
                it.update = (next) => { Object.assign(m.props, next); if (m.box) m.paint(); };
                Object.defineProperty(it, "element", { get: () => m.box });
                return it;
            },
            areas: [],
        }),
        screen: Object.freeze({ get current() { return screen; }, get view() { return viewOf(); }, get weekend() { return null; }, get covered() { return false; }, is: (id) => screen === id }),
        menu: Object.freeze({ open() { }, close() { }, isOpen: false }),
        every: (ms, fn) => { const id = later("interval", fn, ms, true); return handle("every", () => cancel(id)); },
        after: (ms, fn) => { const it = handle("after", () => cancel(id)); const id = later("timeout", () => { handles.delete(it); fn(); }, ms); return it; },
        game: Object.freeze({
            require: (id) => new Promise((resolve) => { later("module", () => resolve({ m: gameModule(id) }), 5); }).then((x) => x.m),
            peek: (id) => (modules.has(id) ? gameModule(id) : null), modules: () => ({ preact }),
            engine: Object.freeze({ on: (n) => handle("engine " + n), send() { } }),
            data: Object.freeze({ get: () => undefined, getMany: () => ({}), children: () => [], watch: () => handle("data"), watchChildren: () => handle("data") }),
            hide: () => handle("hide"), cssText: () => handle("cssText"), elements: () => ({}), registry: () => ({ addons: [], records: {} }),
        }),
    });

    later("core", () => say("poll", {}), 250, true);
    let doc = room;
    const pull = [];
    const stage = {
        std, errors, count, context, document, preact,
        store: null, act: null,
        useStore(module) {
            const client = {
                std, bridge: "http://127.0.0.1:1/x", doc: null, error: null, busy: null, notices: [], snap: null, recap: null, moment: null, continued: 0, docAt: now,
                socket: { call: () => Promise.resolve({ status: "ok", result: {} }), on() { } },
                take(d) { client.doc = d; client.docAt = now; }, topic() { }, notice() { }, tick() { },
                act: () => Promise.resolve(true), xhr: () => Promise.resolve({ doc: (doc && doc.chat) || { lines: [], ready: true } }),
            };
            const load = () => {
                ["error", "snap", "recap", "moment", "continued"].forEach((k) => { client[k] = (doc && doc[k]) || (k === "continued" ? 0 : null); });
                client.snap = (doc && doc.standings) || client.snap;
                const d = doc && doc.doc !== undefined ? doc.doc : doc;
                client.notices = ((d && d.live && d.live.notices) || []).map((n) => Object.assign({ seen: now }, n));
                client.take(d ? JSON.parse(JSON.stringify(d)) : { room: null });
            };
            const made = module.create(client, { now: () => now, log: (l) => errors.push(l) });
            pull.push(load);
            load();
            stage.act = made.act;
            // options.seen(state, path) gives the state as the screens get it.
            const seen = options.seen || ((state) => state);
            const select = (by) => (typeof by === "function" ? (state) => by(seen(state, "")) : by);
            const hear = (by, fn) => (typeof by === "function" ? fn : (is, was) => fn(seen(is, by || ""), was));
            stage.store = Object.assign({}, made, {
                get: () => seen(made.get(), ""),
                watch(by, fn, o) { const off = made.watch(select(by), hear(by, fn), o); watchers.add(off); return () => { watchers.delete(off); off(); }; },
                on(...a) { const off = made.on(...a); watchers.add(off); return () => { watchers.delete(off); off(); }; },
                openChat(...a) { const off = made.openChat(...a); watchers.add(off); return () => { watchers.delete(off); off(); }; },
            });
        },
        set(next) { doc = next; pull.forEach((f) => guard("store", f)); },
        go(id) {
            screen = id;
            mounts.forEach((m) => { if (shows(m.area)) draw(m); else undraw(m); });
            say("screen", { id, view: viewOf() });
        },
        async run(ms) {
            const end = now + ms;
            for (let i = 0; i < 100000; i++) {
                for (let k = 0; k < 6; k++)
                    await Promise.resolve();
                let first = null;
                jobs.forEach((j, id) => { if (j.at <= end && (!first || j.at < first[1].at)) first = [id, j]; });
                if (!first)
                    break;
                const [id, job] = first;
                now = Math.max(now, job.at);
                if (job.every) job.at = now + job.every;
                else jobs.delete(id);
                if (job.kind !== "module" && job.kind !== "core") count.fired++;
                if (job.kind === "frame") count.frames++;
                guard(job.kind, () => job.fn(now - start));
            }
            now = end;
        },
        async idle(ms) {
            const was = Object.assign({}, count);
            await stage.run(ms);
            return { timers: count.fired - was.fired, frames: count.frames - was.frames, layout: count.layout - was.layout };
        },
        text: () => document.body.textContent,
        left() {
            const heardOn = (t) => t.listeners() + (t.childNodes ? t.childNodes.reduce((n, c) => n + heardOn(c), 0) : 0);
            return {
                timers: [...jobs.values()].filter((j) => j.kind !== "module" && j.kind !== "core").map((j) => j.kind).sort(),
                handles: [...handles].map((x) => x.kind).sort(),
                watchers: watchers.size,
                listeners: window.listeners() + document.listeners() + heardOn(document.documentElement),
                signals: [...signals].reduce((n, s) => n + s.size(), 0), subscribed,
                body: document.body.childNodes.length, head: document.head.childNodes.length,
                classes: (document.body.className + " " + document.documentElement.className).trim(),
                patched: patched(),
            };
        },
    };
    return stage;
}

export function loadModule(folder, name, stage) {
    const made = {};
    const load = (id) => {
        if (id in made)
            return made[id];
        const file = path.join(folder, id + ".js");
        if (!fs.existsSync(file))
            throw Object.assign(new Error(id + ".js is not here"), { missing: id });
        let out;
        stage.context.define = (deps, factory) => {
            const exports = {};
            const args = (factory ? deps : []).map((d) => (d === "exports" ? exports : d === "require" ? () => null : load(d.replace(/^\.\//, ""))));
            out = (factory || deps)(...args) || exports;
        };
        vm.runInContext(fs.readFileSync(file, "utf8"), stage.context, { filename: file });
        return (made[id] = out);
    };
    if (!stage.store)
        stage.useStore(load("store"));
    return load(name);
}
