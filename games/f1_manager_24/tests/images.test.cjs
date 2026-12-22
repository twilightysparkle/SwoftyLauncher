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

test("an inbox team icon follows the active season and other textures keep their source", () => {
    const images = load();
    const TeamLogoConfig = teams();
    class Texture {
        render(props) { return props.src; }
    }
    images.installInboxTeamLogos({ Texture }, images.installTeams(TeamLogoConfig));

    const item = new Texture();
    const stock = "TeamLogos/Standard/Stock8";
    const props = { rootClassName: "InboxItem_texture", src: stock };
    assert.strictEqual(item.render(props), stock);

    const season = images.set("team.8.logo", "coui://season/alphatauri.png", "season");
    assert.strictEqual(item.render(props), "'coui://season/alphatauri.png'");
    assert.strictEqual(props.src, stock);
    assert.strictEqual(item.render({ ...props, src: "Inbox/Staff" }), "Inbox/Staff");
    assert.strictEqual(item.render({ ...props, rootClassName: "TeamSelection_logo" }), stock);

    season.remove();
    assert.strictEqual(item.render(props), stock);
});

test("a track of its own does not blank the team with the same id", () => {
    const images = load();
    const TrackUtil = { getTextureURLForTrackImage: (id) => "Tracks/Stock" + id };
    const TeamLogoConfig = {
        getSmallIconURLForFTeam: (id) => "TeamLogos/Small/Stock" + id,
        getIconURLForFTeam: (id) => "TeamLogos/Standard/Stock" + id,
        getLargeIconURLForFTeam: (id) => "TeamLogos/Full/Stock" + id,
    };
    images.setNone("coui://x/none.svg");
    images.installTracks(TrackUtil);
    images.installTeams(TeamLogoConfig);
    images.customTrack(32, "tracks");
    assert.strictEqual(TrackUtil.getTextureURLForTrackImage(32), "'coui://x/none.svg'");
    assert.strictEqual(TeamLogoConfig.getSmallIconURLForFTeam(32), "TeamLogos/Small/Stock32");
    assert.strictEqual(TeamLogoConfig.getIconURLForFTeam(32), "TeamLogos/Standard/Stock32");
    assert.strictEqual(TeamLogoConfig.getLargeIconURLForFTeam(32), "TeamLogos/Full/Stock32");
});
