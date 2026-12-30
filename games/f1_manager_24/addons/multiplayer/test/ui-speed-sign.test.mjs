// The layer of the game's sim speed sign as the game's own Layer.js and SimSpeedDisplay.js make it, against the real
// mp/native.js. The game's files aren't in the repository:
//   F1M_GAME_UI=<UIGameface folder> node --test test/ui-speed-sign.test.mjs
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { nativeModule } from "./native-module.mjs";

const GAME = process.env.F1M_GAME_UI;

class Element {
    constructor() {
        this.children = [];
        this.attributes = {};
        this.className = "";
        const names = () => this.className.split(/\s+/).filter(Boolean);
        this.classList = { add: (name) => { this.className = [...names(), name].join(" "); }, contains: (name) => names().includes(name), remove: () => {} };
        this.style = {};
    }
    setAttribute(name, value) { this.attributes[name.toLowerCase()] = String(value); }
    getAttribute(name) { return this.attributes[name.toLowerCase()] ?? null; }
    appendChild(child) { child.parentElement = this; this.children.push(child); return child; }
    insertBefore(child, at) { child.parentElement = this; this.children.splice(this.children.indexOf(at), 0, child); }
    removeChild(child) { this.children.splice(this.children.indexOf(child), 1); }
    get lastChild() { return this.children[this.children.length - 1]; }
    get childElementCount() { return this.children.length; }
    getElementsByClassName(name) {
        const found = this.children.flatMap((c) => [...(c.classList.contains(name) ? [c] : []), ...c.getElementsByClassName(name)]);
        found.item = (i) => found[i] || null;
        return found;
    }
}

function game() {
    const body = new Element();
    const document = { body, createElement: () => new Element(), getElementsByClassName: (name) => body.getElementsByClassName(name) };
    const preact = {
        Component: class { constructor() { this.state = this.state || {}; this.props = {}; } setState(s) { this.state = { ...this.state, ...s }; } },
        h: (type, props, ...children) => ({ type, props: { ...props, children } }),
        render: (vnode, parent, old) => (vnode ? old || parent.appendChild(new Element()) : undefined),
    };
    const load = (file, deps) => {
        const exports = {};
        const any = new Proxy(() => "", { get: (_t, name) => (name === "__esModule" ? true : any), apply: () => "" });
        vm.runInNewContext(fs.readFileSync(path.join(GAME, "js", file), "utf8"), {
            document, setTimeout: () => 0, clearTimeout: () => {},
            define: (names, factory) => factory(...names.map((n) => (n === "exports" ? exports : n === "require" ? null : deps[n.split("/").pop()] || any))),
        });
        return exports;
    };
    const { Layer } = load("common/components/Layer.js", { preact, CSSUtil: { loadCSS: () => {} } });
    const { SimSpeedDisplay } = load("project/modules/raceWeekend/SimSpeedDisplay.js", { preact, Layer: { Layer }, CSSUtil: { loadCSS: () => {} } });
    return { document, Layer, SimSpeedDisplay };
}

test("the speed sign's layer stays after a pause, without a priority, and covers nothing", { skip: !GAME && "F1M_GAME_UI is not set" }, () => {
    const { document, Layer, SimSpeedDisplay } = game();
    const sign = new SimSpeedDisplay();
    sign.props = { isPaused: false, playbackRate: 1 };
    const draw = () => sign.render(sign.props, sign.state);
    assert.equal(draw(), null, "no layer before the first change");

    sign.componentWillReceiveProps({ isPaused: true, playbackRate: 1 });
    const drawn = draw();
    assert.equal(drawn.type, Layer);
    const layer = new Layer();
    layer.props = drawn.props;
    layer.componentWillMount();
    layer.render(layer.props);
    sign.onHideDisplay();
    assert.equal(draw().type, Layer, "hidden by a class, its layer stays");

    const [box] = document.getElementsByClassName("LayerCollection");
    assert.equal(box.children.length, 1);
    assert.equal(box.children[0].getAttribute("layerPriority"), null);
    assert.equal(nativeModule(document).covered(), false);
});
