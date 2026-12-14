"use strict";
const test = require("node:test");
const assert = require("node:assert");
const fs = require("node:fs");
const path = require("node:path");

function load() {
    let module = null;
    const log = { core: { warn() {}, info() {}, error() {} } };
    const define = (deps, factory) => { module = {}; factory(null, module, log); };
    new Function("define", fs.readFileSync(path.join(__dirname, "..", "core", "std", "images.js"), "utf8"))(define);
    return module;
}

function teams() {
    return { getIconURLForFTeam: (id) => "TeamLogos/Standard/Stock" + id };
}

test("a game record hands the game's own path to the Texture component and removing it brings the stock logo back", () => {
    const images = load();
    const TeamLogoConfig = teams();
    images.installTeams(TeamLogoConfig);
    assert.strictEqual(TeamLogoConfig.getIconURLForFTeam(3), "TeamLogos/Standard/Stock3");
    const handle = images.set("team.3.logo", "TeamLogos/Standard/Ferrari", "seasons", true);
    assert.strictEqual(TeamLogoConfig.getIconURLForFTeam(3), "TeamLogos/Standard/Ferrari");
    assert.strictEqual(TeamLogoConfig.getIconURLForFTeam(4), "TeamLogos/Standard/Stock4");
    handle.remove();
    assert.strictEqual(TeamLogoConfig.getIconURLForFTeam(3), "TeamLogos/Standard/Stock3");
});

test("a file record is still a quoted texture and a later game record takes its place", () => {
    const images = load();
    const TeamLogoConfig = teams();
    images.installTeams(TeamLogoConfig);
    images.set("team.3.logo", "coui://x/a.png", "a");
    assert.strictEqual(TeamLogoConfig.getIconURLForFTeam(3), "'coui://x/a.png'");
    images.set("team.3.logo", "TeamLogos/Standard/Ferrari", "b", true);
    assert.strictEqual(TeamLogoConfig.getIconURLForFTeam(3), "TeamLogos/Standard/Ferrari");
});

test("a game path that is not a plain game image path is refused and changes nothing", () => {
    const images = load();
    const TeamLogoConfig = teams();
    images.installTeams(TeamLogoConfig);
    for (const bad of ["../x/y", "https://x/y", "/TeamLogos/Standard/Ferrari", "Ferrari", "a/b.png", "a/'b"])
        assert.strictEqual(images.set("team.3.logo", bad, "seasons", true), null, bad);
    assert.strictEqual(TeamLogoConfig.getIconURLForFTeam(3), "TeamLogos/Standard/Stock3");
});
