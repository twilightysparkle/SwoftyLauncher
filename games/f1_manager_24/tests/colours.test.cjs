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

test("the tiles the game paints in a fixed colour follow the season for as long as its record applies", () => {
    const colours = load();
    const sheets = [];
    colours.install(color, body(), (css) => {
        const sheet = { css, set(next) { sheet.css = next; } };
        sheets.push(sheet);
        return sheet;
    });
    colours.set("team.1", { primary: "#111111" }, "a");
    assert.strictEqual(sheets.length, 0);
    const red = colours.set("team.3", { primary: "#677EBC", fanfare1: "#17265C" }, "a");
    const sauber = colours.set("team.9", { primary: "#6CC4EE", fanfare1: "#1C2A5E" }, "a");
    assert.strictEqual(sheets.length, 1);
    assert.ok(sheets[0].css.includes("body .TeamLabel_teamIconContainer.team9,"));
    assert.ok(sheets[0].css.includes("background-color: var(--team9-fanfare1);"));
    assert.ok(sheets[0].css.includes("body .RaceStandingsRow_teamColor.isInCamera.team3 { background-color: var(--team3); }"));
    sauber.remove();
    assert.ok(!sheets[0].css.includes("team9") && sheets[0].css.includes("team3"));
    red.remove();
    assert.strictEqual(sheets[0].css, "");
});

test("a painted logo is black or white, whichever can be read on the season's tile", () => {
    const colours = load();
    let css = "";
    colours.install(color, body(), (first) => { css = first; return { set(next) { css = next; } }; });
    const ink = (slot) => (css.match(new RegExp("hasTeamColorBackground\\.team" + slot + " \\{ filter: var\\(--(\\w+)Color-filter")) || [])[1];
    colours.set("team.5", { primary: "#FFF500" }, "a");
    colours.set("team.6", { primary: "#FFFFFF", fanfare1: "#0F2A66" }, "a");
    colours.set("team.7", { primary: "#B0404C" }, "a");
    colours.set("team.8", { primary: "#FFFFFF", fanfare1: "#141E46", fanfare2: "#C8102E" }, "a");
    assert.deepStrictEqual([5, 6, 7, 8].map(ink), ["black", "black", "white", "white"]);
    assert.strictEqual(ink(10), undefined);
    const later = colours.set("team.5", { primary: "#17191C" }, "b");
    assert.strictEqual(ink(5), "white");
    later.remove();
    assert.strictEqual(ink(5), "black");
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

test("the colour a slot has now is its newest record's, and none without one", () => {
    const colours = load();
    colours.install(color, body());
    assert.strictEqual(colours.primary(2), null);
    const first = colours.set("team.2", { primary: "#b4bbc2" }, "a");
    const second = colours.set("team.2", { primary: "#FF8000" }, "b");
    assert.strictEqual(colours.primary(2), "#FF8000");
    second.remove();
    assert.strictEqual(colours.primary(2), "#B4BBC2");
    first.remove();
    assert.strictEqual(colours.primary(2), null);
});

test("a season's team list colours a slot without a colour record of its own", () => {
    const colours = load();
    const stock = { 1: "#E8002D", 8: "#6692FF", 9: "#52E252" };
    const season = { id: "s/2026", addon: "s", key: "2026", teams: [
        { team: 1, colour: "#e8002d" }, { team: 8, colour: "#112233" }, { team: 9, colour: "#c00a26" }, { team: 9 }, { team: 32, colour: "#445566" }, null] };
    const own = { key: "team.8", addon: "s", when: { career: "2026" }, data: { primary: "#111111" } };
    const other = { key: "team.9", addon: "x", when: { career: "2026" }, data: { primary: "#222222" } };
    const made = colours.fromCareers([{ id: "stock", key: "stock" }, season], [own, other], stock);
    assert.deepStrictEqual(made, [{ id: "s/2026#team.9", addon: "s", key: "team.9", when: { career: "s/2026" },
        data: { primary: "#C00A26", fanfare1: "#C00A26", fanfare2: "#FFFFFF" } }]);
    const named = { key: "team.9", addon: "x", when: { career: ["s/2026"] }, data: { primary: "#222222" } };
    assert.deepStrictEqual(colours.fromCareers([season], [own, named], stock), []);
});
