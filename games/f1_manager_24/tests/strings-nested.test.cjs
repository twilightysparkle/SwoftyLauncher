"use strict";
const test = require("node:test");
const assert = require("node:assert");
const fs = require("node:fs");
const path = require("node:path");

function load() {
    let deps = null;
    let factory = null;
    new Function("define", fs.readFileSync(path.join(__dirname, "..", "core", "std", "strings.js"), "utf8"))((d, f) => { deps = d; factory = f; });
    const exports = {};
    factory.apply(null, deps.map((d) => (d === "exports" ? exports : d === "require" ? () => ({}) : { core: { warn() {} } })));
    return exports;
}

const NAMES = {
    "StaffName_Forename_Male_Sébastien_sw": "Sébastien",
    "StaffName_Forename_Male_Jérôme_sw": "Jérôme",
    "StaffName_Forename_Male_JeanÉric_sw": "Jean-Éric",
    "StaffName_Surname_Gutiérrez_sw": "Gutiérrez",
    "StaffName_Surname_Bourdais_sw": "Bourdais",
    "A key-with spaces": "Spaced",
};

function game() {
    const strings = load();
    const asked = [];
    const localisation = { translate(str) { asked.push(str); return "game"; } };
    strings.install(localisation, null);
    for (const [key, en] of Object.entries(NAMES)) strings.set(key, { en }, "pack");
    return { strings, asked, translate: (str) => localisation.translate(str) };
}

const full = (first, last) => `[StaffName_FullName:Forename=|[${first}]|:Surname=|[${last}]|]`;
const resolved = (first, last) => `[StaffName_FullName:Forename=||${first}||:Surname=||${last}||]`;

test("a full name gets both names, accents included", () => {
    const g = game();
    const cases = [
        ["StaffName_Forename_Male_Sébastien_sw", "StaffName_Surname_Bourdais_sw"],
        ["StaffName_Forename_Male_Jérôme_sw", "StaffName_Surname_Bourdais_sw"],
        ["StaffName_Forename_Male_JeanÉric_sw", "StaffName_Surname_Gutiérrez_sw"],
    ];
    for (const [first, last] of cases) {
        g.translate(full(first, last));
        assert.strictEqual(g.asked.pop(), resolved(NAMES[first], NAMES[last]));
    }
});

test("an accented name on its own is the pack's text", () => {
    const g = game();
    assert.strictEqual(g.translate("[StaffName_Surname_Gutiérrez_sw]"), "Gutiérrez");
    assert.deepStrictEqual(g.asked, []);
});

test("a nested key may hold spaces and hyphens", () => {
    const g = game();
    assert.strictEqual(g.strings.nested("[Outer:A=|[A key-with spaces]|]"), "[Outer:A=||Spaced||]");
});

test("an unknown key stays as it is", () => {
    const g = game();
    const unknown = "StaffName_Forename_Male_Zoë_sw";
    assert.strictEqual(g.strings.nested(full(unknown, "StaffName_Surname_Bourdais_sw")),
        `[StaffName_FullName:Forename=|[${unknown}]|:Surname=||Bourdais||]`);
    assert.strictEqual(g.strings.nested(full(unknown, "StaffName_Surname_Zoë_sw")), null);
});
