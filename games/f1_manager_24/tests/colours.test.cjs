"use strict";
const test = require("node:test");
const assert = require("node:assert");
const fs = require("node:fs");
const path = require("node:path");

function load() {
    let module = null;
    const log = { core: { warn() {}, info() {}, error() {} } };
    const define = (deps, factory) => { module = {}; factory(null, module, log); };
    new Function("define", fs.readFileSync(path.join(__dirname, "..", "core", "std", "colours.js"), "utf8"))(define);
    return module;
}

function color(hex) {
    if (!/^#[0-9A-F]{6}$/i.test(hex))
        return null;
    const n = parseInt(hex.slice(1), 16);
    const [r, g, b] = [n >> 16, (n >> 8) & 255, n & 255];
    return {
        toCSSHex: () => "#" + hex.slice(1).toUpperCase(),
        toColorMatrix: () => "coh-color-matrix(" + r / 255 + "," + g / 255 + "," + b / 255 + ")",
        toTriplet: () => r + ", " + g + ", " + b,
    };
}

function body() {
    const props = new Map();
    return { props, style: { setProperty: (k, v) => props.set(k, v), removeProperty: (k) => props.delete(k) } };
}

test("a colour record sets every variant of its slot and removing it brings the stock rule back", () => {
    const colours = load();
    const page = body();
    colours.install(color, page);
    const handle = colours.set("team.5", { primary: "#F596C8", fanfare1: "#112233", fanfare2: "#FFFFFF" }, "a");
    assert.strictEqual(page.props.size, 9);
    assert.strictEqual(page.props.get("--team5"), "#F596C8");
    assert.strictEqual(page.props.get("--team5-triplet"), "245, 150, 200");
    assert.ok(page.props.get("--team5-filter").startsWith("coh-color-matrix("));
    assert.strictEqual(page.props.get("--team5-fanfare1"), "#112233");
    assert.strictEqual(page.props.get("--team5-fanfare2"), "#FFFFFF");
    assert.ok(page.props.has("--team5-fanfare2-filter") && page.props.has("--team5-fanfare1-triplet"));
    handle.remove();
    assert.strictEqual(page.props.size, 0);
    assert.deepStrictEqual(colours.active(), []);
});

test("the fanfare colours default to the primary and the secondary to the first", () => {
    const colours = load();
    const page = body();
    colours.install(color, page);
    colours.set("team.8", { primary: "#2B4562" }, "a");
    assert.strictEqual(page.props.get("--team8-fanfare1"), "#2B4562");
    assert.strictEqual(page.props.get("--team8-fanfare2"), "#2B4562");
});

test("two records on one slot stack and the earlier one returns when the later one goes", () => {
    const colours = load();
    const page = body();
    colours.install(color, page);
    const a = colours.set("team.1", { primary: "#111111" }, "a");
    const b = colours.set("team.1", { primary: "#222222" }, "b");
    assert.strictEqual(page.props.get("--team1"), "#222222");
    b.remove();
    assert.strictEqual(page.props.get("--team1"), "#111111");
    a.remove();
    assert.strictEqual(page.props.size, 0);
});

test("a bad key or colour is refused and touches nothing", () => {
    const colours = load();
    const page = body();
    colours.install(color, page);
    assert.strictEqual(colours.set("logo.5", { primary: "#111111" }, "a"), null);
    assert.strictEqual(colours.set("team.5", { primary: "red" }, "a"), null);
    assert.strictEqual(colours.set("team.5", { primary: "#111111", fanfare2: "x" }, "a"), null);
    assert.strictEqual(page.props.size, 0);
    colours.install(null, null);
    assert.strictEqual(colours.set("team.5", { primary: "#111111" }, "a"), null);
});

test("other slots are left alone", () => {
    const colours = load();
    const page = body();
    colours.install(color, page);
    page.props.set("--team32", "#ABCDEF");
    const h = colours.set("team.3", { primary: "#111111" }, "a");
    h.remove();
    assert.strictEqual(page.props.get("--team32"), "#ABCDEF");
});
