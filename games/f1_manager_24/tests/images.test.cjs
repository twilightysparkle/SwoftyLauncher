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

function characters() {
    class CharacterImage {
        render(props, state) { return state.faceImage; }
    }
    return { CharacterImage };
}

test("a person the season start moved keeps the season's picture and whoever holds their old id shows their own", () => {
    const images = load();
    const module = characters();
    images.installStaff(module);
    const face = (staffId) => new module.CharacterImage().render({ staffId }, { faceImage: "game" });
    let moved = null;
    images.setMovedStaff(() => moved);
    images.set("staff.2014.face", "coui://s/2014.png", "season", false, true);
    images.set("staff.2016.face", "coui://s/2016.png", "season", false, true);
    images.set("staff.2022.face", "coui://m/2022.png", "faces");
    assert.strictEqual(face(2014), "'coui://s/2014.png'");
    assert.strictEqual(face(30000), "game");

    moved = [[2014, 30000], [2022, 30001]];
    assert.strictEqual(face(30000), "'coui://s/2014.png'");
    assert.strictEqual(face(2014), "game");
    assert.strictEqual(face(2016), "'coui://s/2016.png'");
    assert.strictEqual(face(2022), "'coui://m/2022.png'");
    assert.strictEqual(face(30001), "game");
});

test("a season driver without a suit in the game's photo list wears the one of their team", () => {
    const store = {
        "Staff/9": { teamID: 3, staffType: 0, gender: 0 },
        "Staff/40": { teamID: 3, staffType: 1, gender: 0 },
        "Staff/50": { teamID: -1, staffType: 0, gender: 0 },
        "Staff/60": { teamID: 32, staffType: 0, gender: 0 },
        "Staff/40/Photo": { BodyType: 1 },
        "StaffConstants/Overalls/F1/3/0/0": { 0: "Bodies/RedBull", 1: "Bodies/RedBullThin" },
        "StaffConstants/Overalls/F1/3/1/0": { 0: "Bodies/RedBullStaff", 1: "Bodies/RedBullStaffThin" },
    };
    const DataStore = { getValue: (context, name) => (store[context.join("/")] || {})[name] };
    const images = load();
    const module = { CharacterImage: class { render(props, state) { return state.bodyImage; } } };
    images.installStaff(module, DataStore);
    const body = (staffId, bodyImage, props, state) => new module.CharacterImage().render(Object.assign({ staffId }, props), Object.assign({ bodyImage }, state));
    const missing = "StaffPhotos/Bodies/MissingBody";
    assert.strictEqual(body(9, missing), missing);

    for (const id of [9, 40, 50, 60])
        images.set("staff." + id + ".face", "coui://s/" + id + ".png", "season", false, true);
    assert.strictEqual(body(9, missing), "Bodies/RedBull");
    assert.strictEqual(body(9, undefined), "Bodies/RedBull");
    assert.strictEqual(body(9, "StaffPhotos/Bodies/Free_Driver_Thick_premultiplied"), "Bodies/RedBull");
    assert.strictEqual(body(40, missing), "Bodies/RedBullStaffThin");
    assert.strictEqual(body(50, missing), missing);
    assert.strictEqual(body(60, missing), missing);
    assert.strictEqual(body(9, "Bodies/Ferrari"), "Bodies/Ferrari");
    assert.strictEqual(body(9, missing, { overwriteBodyImageTeam: 1 }), missing);
    assert.strictEqual(body(9, missing, {}, { customSuit: true }), missing);

    images.set("staff.9.body", "coui://s/suit.png", "season", false, true);
    assert.strictEqual(body(9, missing), "'coui://s/suit.png'");
});

test("a season driver keeps their face when the game's suit table can't be read", () => {
    const images = load();
    const module = { CharacterImage: class { render(props, state) { return state.faceImage + " " + state.bodyImage; } } };
    images.installStaff(module, { getValue() { throw new Error("no such context"); } });
    images.set("staff.9.face", "coui://s/9.png", "season", false, true);
    assert.strictEqual(new module.CharacterImage().render({ staffId: 9 }, { faceImage: "game", bodyImage: "MissingBody" }), "'coui://s/9.png' MissingBody");
});
