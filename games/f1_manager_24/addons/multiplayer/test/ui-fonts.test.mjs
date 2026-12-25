import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const folder = path.join(path.dirname(fileURLToPath(import.meta.url)), "../ui/swofty/addons/swofty.f1m-multiplayer/mp");
const files = (end) => fs.readdirSync(folder).filter((f) => f.endsWith(end)).map((f) => [f, fs.readFileSync(path.join(folder, f), "utf8")]);
const rules = files(".css").flatMap(([file, css]) => [...css.replace(/\/\*[^]*?\*\//g, "").matchAll(/([^{}]+)\{([^{}]*)\}/g)]
    .filter((m) => /font-family|font:/.test(m[2])).map((m) => ({ file, selectors: m[1].split(",").map((s) => s.trim()), body: m[2] })));

// The game's classes that set a font themselves, so an element around them can't give them the letters of other scripts.
const NAMED = {
    CarouselContent_label: "Display",
    FrontendContinueButton_saveDescr: "Paragraph",
    ContinueButton_title: "Display",
    ControlPanel_hideUILabel: "F1",
    DialogHorizontalBox_title: "Display",
    DialogHorizontalBox_description: "Paragraph",
    InboxContent_subjectLabel: "Display",
    InboxBodySectionSegment_text: "Paragraph",
    InboxBody_responseLabel: "Paragraph",
    Notification_title: "Display",
    Notification_footer_body: "Paragraph",
    PostRaceResultItem_driverName: "F1",
    RaceControlNotification_title: "Display",
    SimpleButton_label: "F1",
    TeamManagementStandings_headerTop: "Display",
    TeamManagementStandings_headerBottom: "Display"
};
// These have such a font too, and only ever show our own English words.
const FIXED = ["FrontendContinueButton_continue", "InboxContent_senderPositionLabel", "PostRaceTable_titleMain", "PostRaceTable_titleRace", "PostRaceResultItem_cell", "DSCollectionTable_cell", "CarSetupFuel_descr"];

test("every font of ours has the Cyrillic and the Japanese letters behind it", () => {
    assert.ok(rules.length > 40);
    for (const { file, selectors, body } of rules)
        assert.match(body, /font-family: (F1|Display|Paragraph)Font, Mp\1Ru, Mp\1Jp;/, file + ": " + selectors.join(", "));
});

test("every text of the game that can hold a player's name has them too", () => {
    for (const [name, font] of Object.entries(NAMED)) {
        const mine = rules.filter((r) => r.selectors.some((s) => new RegExp("\\." + name + "(?![\\w-])[^ ]*$").test(s)));
        assert.ok(mine.some((r) => r.body.includes(font + "Font, Mp")), name);
        for (const s of mine.flatMap((r) => r.selectors).filter((x) => x.includes("." + name)))
            assert.ok(s.match(/\./g).length > 1, s + " must win over the game's own rule");
    }
});

test("a heading, label or title of the game's that we draw is in one of the two lists, or takes the font around it", () => {
    const inherits = /^(StatusBar_label|RaceControlNotification_label|InboxContent_(senderLabel|responseLabel)|TeamManagementStandingsTeam_iconLabels?|TeamManagementStandings_headerText|RaceControlNotification_titleContainer)$/;
    for (const [file, source] of files(".js"))
        for (const [, words] of source.matchAll(/className: (?:Kit\.)?(?:cls\()?"([^"]+)"/g))
            for (const name of words.split(" ").filter((w) => /^[A-Z]\w*_\w*(title|label|heading|name|descr|subject)\w*$/i.test(w)))
                assert.ok(NAMED[name] || FIXED.includes(name) || inherits.test(name), file + " draws " + name);
});
