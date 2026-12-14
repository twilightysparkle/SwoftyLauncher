"use strict";
const test = require("node:test");
const assert = require("node:assert");
const fs = require("node:fs");
const path = require("node:path");

function load(file) {
    let module = null;
    const define = (deps, factory) => { module = {}; factory(null, module); };
    new Function("define", fs.readFileSync(path.join(__dirname, "..", "core", "lib", file), "utf8"))(define);
    return module;
}

const options = load("options.js");
const record = (key, data) => ({ addon: "swofty.multiplayer", key, data });

test("a hidden text option stays off the menu while its value is not listed again", () => {
    const rows = options.forMenu(
        [record("bridge", { type: "text", label: "Bridge", default: "", hidden: true })],
        { bridge: "http://127.0.0.1:47990/swofty/f1m/s/options" },
    );
    assert.deepStrictEqual(rows, []);
});

test("a visible text option is a read-only row with its value", () => {
    const rows = options.forMenu([record("note", { type: "text", label: "Note", default: "" })], { note: "hi" });
    assert.strictEqual(rows.length, 1);
    assert.strictEqual(rows[0].type, "fixed");
    assert.strictEqual(rows[0].value, "hi");
    assert.strictEqual(rows[0].label, "Note");
});

test("toggles, choices and undeclared values still list as before", () => {
    const rows = options.forMenu(
        [
            record("on", { type: "toggle", default: true }),
            record("corner", { type: "choice", default: "a", values: ["a", { value: "b", label: "Bee" }] }),
        ],
        { on: true, corner: "a", extra: 3 },
    );
    assert.deepStrictEqual(rows.map((r) => [r.key, r.type]), [["on", "toggle"], ["corner", "choice"], ["extra", "fixed"]]);
    assert.deepStrictEqual(rows[1].values, [{ value: "a", label: "a" }, { value: "b", label: "Bee" }]);
});
