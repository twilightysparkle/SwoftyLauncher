import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";
import { Note } from "./note-module.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const dir = path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer/mp");
const source = fs.readFileSync(path.join(dir, "kit.js"), "utf8");
const css = fs.readFileSync(path.join(dir, "kit.css"), "utf8");

function h(type, attributes, ...children) {
    if (attributes && attributes.children !== undefined) {
        if (!children.length)
            children = [attributes.children];
        delete attributes.children;
    }
    const flat = children.flat(Infinity).filter((c) => typeof c !== "boolean" && c !== null && c !== undefined);
    if (typeof type === "function")
        return type.stock ? { type: type.stock, props: attributes, children: flat } : type(Object.assign({ children: flat }, attributes));
    return { type, props: attributes || {}, children: flat };
}

function kit({ body = {}, modules = {} } = {}) {
    let Kit = null;
    const document = { body: { style: { getPropertyValue: (n) => body[n] || "" } } };
    vm.runInNewContext(source, { define: (_d, f) => { Kit = f(Note); }, document, Promise });
    const log = { css: 0, removed: 0 };
    const std = {
        h,
        css: () => { log.css += 1; return { remove: () => { log.removed += 1; } }; },
        game: { require: (p) => modules[p] ? Promise.resolve(modules[p]) : Promise.reject(new Error("no " + p)) },
    };
    return { Kit, std, log };
}

function stock(name) {
    const f = function () { };
    f.stock = name;
    return f;
}

const GAME = {
    "project/components/SimpleButton": { SimpleButton: stock("SimpleButton") },
    "project/components/TeamLogo": { TeamLogo: stock("TeamLogo"), TeamLogoSmall: stock("TeamLogoSmall"), TeamLogoBig: stock("TeamLogoBig") },
};

class Behaviour {
    render(props) {
        return { type: "div", attributes: { className: props.rootClassName }, children: props.children };
    }
}
GAME["common/components/ButtonBehaviour"] = { ButtonBehaviour: Behaviour };
GAME["common/components/Focusable"] = { decorate: (type) => Object.assign(stock("PickRow"), { type }) };

function find(node, test) {
    if (!node || typeof node !== "object")
        return null;
    if (test(node))
        return node;
    for (const c of node.children) {
        const hit = find(c, test);
        if (hit)
            return hit;
    }
    return null;
}
const has = (name) => (n) => String(n.props && n.props.className || "").split(" ").includes(name);
const words = (n) => typeof n === "object" ? n.children.map(words).join(" ") : String(n);

test("every stock team colour, black and white read on the game's background and under their ink", () => {
    const { Kit } = kit();
    const seen = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10].map((t) => Kit.teamColour(t)).concat(["#000000", "#FFFFFF", "#00004F", "#777777"].map(Kit.model.shades));
    for (const c of seen) {
        assert.ok(Kit.model.contrast(c.text, "#15151E") >= 4.5, "text of " + c.fill);
        assert.ok(Kit.model.contrast(c.ink, c.fill) >= 4, "ink on " + c.fill);
    }
    assert.equal(Kit.teamColour(4).text, "#27F4D2", "a light colour stays as it is");
});

test("a colour the game set on the page wins over the stock one", () => {
    const { Kit } = kit({ body: { "--team32": "#101010", "--team1": "#00FF00" } });
    assert.equal(Kit.teamColour(1).fill, "#00FF00");
    assert.equal(Kit.teamColour(32).fill, "#101010");
    assert.equal(Kit.teamColour(null).fill, "#F7F4F1");
    assert.equal(Kit.teamVar(32), "var(--team32)");
    assert.equal(Kit.teamVar(99), "var(--mp-idle)", "no such variable, so not a transparent line");
});

test("cls joins strings, lists and conditions", () => {
    const { Kit } = kit();
    assert.equal(Kit.cls("a", null, ["b", { c: 1, d: 0 }], false), "a b c");
});

test("the stylesheet is loaded once and removed with the last user", () => {
    const { Kit, std, log } = kit({ modules: GAME });
    const a = Kit.use(std);
    const b = Kit.use(std);
    a();
    a();
    assert.deepEqual(log, { css: 1, removed: 0 });
    b();
    assert.deepEqual(log, { css: 1, removed: 1 });
    Kit.use(std)();
    assert.deepEqual(log, { css: 2, removed: 2 });
});

test("buttons and logos draw before the game's components are there and with them after", async () => {
    const { Kit, std } = kit({ modules: GAME });
    Kit.use(std);
    let pressed = 0;
    const button = () => Kit.h(Kit.Button, { label: "Ready", onSelect: () => { pressed += 1; } });
    const early = find(button(), has("SimpleButton_root"));
    early.props.onClick();
    assert.equal(pressed, 1);
    assert.equal(Kit.h(Kit.TeamMark, { team: 1 }).children.length, 0);
    assert.equal(await Kit.ready(), true);
    const late = find(button(), (n) => n.type === "SimpleButton");
    assert.equal(late.props.focusable, false, "never takes the game's focus by itself");
    late.props.onSelect();
    assert.equal(pressed, 2);
    assert.equal(Kit.h(Kit.TeamMark, { team: 1 }).children[0].type, "TeamLogoSmall");
    assert.equal(Kit.h(Kit.TeamMark, { team: 1, size: "xl" }).children[0].type, "TeamLogo");
    assert.equal(Kit.h(Kit.TeamMark, { team: 1, size: "full" }).children[0].type, "TeamLogoBig");
});

test("a missing game component leaves a working kit", async () => {
    const { Kit, std } = kit();
    Kit.use(std);
    assert.equal(await Kit.ready(), false);
    assert.ok(find(Kit.h(Kit.Button, { label: "Leave" }), has("SimpleButton_root")));
    assert.equal(Kit.h(Kit.TeamMark, { team: 1 }).children.length, 0);
});

test("a disabled button does nothing and says why", () => {
    const { Kit, std } = kit();
    Kit.use(std);
    let pressed = 0;
    const b = Kit.h(Kit.Button, { label: "Start", disabled: true, why: "Alex isn't ready", onSelect: () => { pressed += 1; } });
    find(b, has("SimpleButton_root")).props.onClick();
    assert.equal(pressed, 0);
    assert.match(words(b), /Alex isn't ready/);
});

test("a row shows the player, the state in words and only reacts when it can be picked", () => {
    const { Kit, std } = kit();
    Kit.use(std);
    let picked = null;
    const name = Kit.h(Kit.PlayerName, { name: "Alex", me: true, host: true });
    const row = Kit.h(Kit.Row, { team: 2, title: name, state: "waiting", stateText: "Not ready", userData: 7, onSelect: (d) => { picked = d; } });
    assert.equal(words(row).replace(/\s+/g, " ").trim(), "Alex (you) \u00b7 Host Not ready");
    assert.ok(find(row, has("mp-tone-waiting")));
    row.props.onClick();
    assert.equal(picked, 7);
    assert.equal(Kit.h(Kit.Row, { title: "x", disabled: true, onSelect() { } }).props.onClick, undefined);
});

test("a row that can be picked is the game's own pressable, focusable only when asked", async () => {
    const { Kit, std } = kit({ modules: GAME });
    Kit.use(std);
    await Kit.ready();
    let picked = null;
    const ref = () => { };
    const row = Kit.h(Kit.Row, { title: "Alex", focus: true, end: "x", elRef: ref, style: { width: "1vh" }, userData: 3, onSelect: (d) => { picked = d; } });
    assert.equal(row.type, "PickRow");
    assert.equal(row.props.focusable, true);
    row.props.onSelect();
    assert.equal(picked, 3);
    let halted = 0;
    find(row, has("mp-row-end")).props.onClick({ stopPropagation: () => { halted += 1; } });
    assert.equal(halted, 1, "a button at the end of a row doesn't pick the row");
    assert.equal(Kit.h(Kit.Row, { title: "Alex", onSelect() { } }).props.focusable, false);
    assert.equal(Kit.h(Kit.Row, { title: "Alex" }).type, "div");
});

test("a title wraps by word, with the last name or the count kept with its and", () => {
    const { Kit, std } = kit();
    Kit.use(std);
    const drawn = (t) => find(Kit.h(Kit.Title, {}, t), has("mp-title-text")).children.map(words);
    assert.deepEqual(drawn("Waiting for you, Quinn and Sky"), ["Waiting", "for", "you,", "Quinn", "and Sky"]);
    assert.deepEqual(drawn("Waiting for Alex, Sam and 4 more"), ["Waiting", "for", "Alex,", "Sam", "and 4 more"]);
    assert.deepEqual(drawn("Waiting for Alex"), ["Waiting for Alex"]);
    assert.deepEqual(drawn("You and Sam, wait"), ["You and Sam, wait"]);
    assert.match(css, /\.mp-title-part \{ max-width: 100%;[^}]*overflow-wrap: break-word; \}/, "a very long name can still break");
});

test("a title with a width takes the largest size that needs at most two lines", () => {
    const { Kit, std } = kit();
    Kit.use(std);
    const fit = Kit.model.fitTitle;
    assert.equal(fit("Waiting for Ash, Quinn and Sky", "l", 29), "l");
    assert.equal(fit("Waiting for Ash, Quinn and Sky", "hero", 29), "l");
    assert.equal(fit("Waiting for Alexandria Featherstonehaugh and WWWWWWWWWWWWWWWWWWWWWWWW", "l", 29), "s");
    assert.equal(fit("Race day", "hero", 118), "hero");
    assert.equal(fit("Waiting for Ash, Quinn and Sky", "l"), "l", "no width, no change");
    const title = Kit.h(Kit.Title, { size: "hero", width: 29 }, "Waiting for Ash, Quinn and Sky");
    assert.ok(has("mp-title-l")(title));
});

const PARTS = {
    "common/util/CSSUtil": { loadCSS() { } },
    "project/components/PanelWithFocusableChildren": { PanelWithFocusAppearance: stock("Panel"), PanelWithFocusableChildren: stock("FocusPanel") },
    "project/components/dataTable/DSCollectionFocusableRow": { DSCollectionRowBase: stock("RowBase") },
    "common/components/Tab": { Tab: stock("Tab") },
    "project/components/TabBarWithInputIcons": { TabBarWithInputIcons: stock("TabBar") },
    "project/components/ButtonTile": { ButtonTile: stock("ButtonTile") },
    "project/components/IconButton": { IconButton: stock("IconButton") },
    "project/components/IconLabel": { IconLabel: stock("IconLabel") },
    "project/components/InfoPanel": { InfoPanel: stock("InfoPanel") },
    "project/modules/dialogsModule/components/HorizontalDialogBox": { ModalHorizontalDialogBox: stock("Dialog") },
};
const is = (type) => (n) => n.type === type;

test("a panel is the game's, with its heading, second line and buttons, and takes the focus only when asked", async () => {
    const { Kit, std } = kit({ modules: { ...GAME, ...PARTS } });
    Kit.use(std);
    await Kit.ready();
    let closed = 0;
    const panel = Kit.h(Kit.Panel, { title: "Room", sub: "3 players", width: "38rem", onClose: () => { closed += 1; } }, "body");
    assert.equal(panel.props.style.width, "38rem");
    assert.match(words(find(panel, is("Panel"))).replace(/\s+/g, " "), /Room 3 players .*body/);
    assert.match(words(Kit.h(Kit.Panel, { title: "Room" }, "one", "two")), /Room.*one.*two/, "the game's h takes the children out of the object it gets");
    find(panel, is("IconButton")).props.onSelect();
    assert.equal(closed, 1);
    assert.ok(find(Kit.h(Kit.Panel, { focus: true }, "x"), is("FocusPanel")));
});

test("a table draws its columns, the own row and the selected row, and picks by id", async () => {
    const { Kit, std } = kit({ modules: { ...GAME, ...PARTS } });
    Kit.use(std);
    await Kit.ready();
    const table = (extra) => Kit.h(Kit.Table, Object.assign({
        columns: [{ id: "n", label: "Player" }, { id: "s", label: "Status", width: "width2" }],
        rows: [{ id: "a", mine: true, cells: { n: "Alex", s: "Ready" }, tones: { s: "ready" } }, { id: "b", selected: true, cells: { n: "Sam" } }],
    }, extra));
    const still = table();
    assert.equal(words(find(still, has("DSCollectionTable_header"))), "Player Status");
    const own = find(still, is("RowBase"));
    assert.equal(own.props.modifiers, "highlightedRow");
    assert.ok(find(own, has("positiveValue")));
    assert.match(words(still), /Sam -/, "an empty cell shows the game's dash");
    let picked = null;
    const row = find(table({ onSelect: (id) => { picked = id; } }), is("PickRow"));
    row.props.onSelect();
    assert.equal(picked, "a");
    assert.equal(row.props.focusable, false);
    assert.ok(row.props.paint(true).filter(Boolean).some(has("DSCollectionTable_focusStripes")));
});

test("tabs, tiles, icon buttons and values pass on what is selected, disabled and counted", async () => {
    const { Kit, std } = kit({ modules: { ...GAME, ...PARTS } });
    Kit.use(std);
    await Kit.ready();
    let tab = null;
    const bar = find(Kit.h(Kit.Tabs, { tabs: [{ id: "a", label: "A" }, { id: "b", label: "B" }], selected: "b", onChange: (id) => { tab = id; } }), is("TabBar"));
    assert.equal(bar.props.toggledIndex, 1);
    bar.props.onChange("b");
    assert.equal(tab, null);
    bar.props.onChange("a");
    assert.equal(tab, "a");
    const tile = Kit.h(Kit.Tile, { label: "Warning", team: 3, selected: true, disabled: true, onSelect() { } });
    assert.equal(find(tile, is("ButtonTile")).props.toggled, true);
    assert.equal(find(tile, is("ButtonTile")).props.onSelect, undefined);
    assert.match(words(tile), /Warning/);
    assert.match(words(Kit.h(Kit.IconButton, { icon: "chat", count: 4 })), /4/);
    assert.equal(find(Kit.h(Kit.IconButton, { icon: "chat", count: 0 }), has("NavTab_notification")), null);
    assert.equal(Kit.h(Kit.Value, { label: "Ann", value: "Ready", tone: "ready" }).props.valueModifiers, "positiveValue");
    const box = Kit.h(Kit.MessageBox, { title: "Leave?", buttons: [{ label: "Leave", onSelect() { } }] });
    assert.ok(has("mp-box")(box), "one element that stays, so taking the mount down takes the box along");
    assert.equal(find(box, is("Dialog")).props.defaultButtons[0].label, "[STRING_LITERAL:Value=|Leave|]");
});

test("a part the game no longer has draws nothing", async () => {
    const { Kit, std } = kit({ modules: GAME });
    Kit.use(std);
    await Kit.ready();
    assert.equal(Kit.h(Kit.Value, { label: "a" }), null);
    assert.equal(Kit.h(Kit.Table, { columns: [{ id: "a" }], rows: [] }), null);
    assert.equal(Kit.h(Kit.Banner, { title: "a" }), null);
    assert.equal(Kit.h(Kit.Panel, { title: "a" }, "x").children.length, 0);
    assert.equal(Kit.toast("a"), false);
});

test("the words after a name are the same everywhere", () => {
    const { Kit } = kit();
    assert.deepEqual([{ me: true, host: true }, { me: true }, { host: true }, {}, null].map(Kit.nameTail), ["(you) \u00b7 Host", "(you)", "\u00b7 Host", "", ""]);
});

test("names read as a sentence at every count", () => {
    const { Kit } = kit();
    const all = ["Alex", "Sam", "Kim", "Jo", "Pat"];
    assert.deepEqual([0, 1, 2, 3, 4, 5].map((n) => Kit.names(all.slice(0, n))),
        ["", "Alex", "Alex and Sam", "Alex, Sam and Kim", "Alex, Sam and 2 more", "Alex, Sam and 3 more"]);
    assert.equal(Kit.names(all, 1), "Alex and 4 more");
    assert.equal(Kit.names(all.slice(0, 3), 2), "Alex and 2 more");
});

test("Cyrillic and Japanese letters load the game's own files for them, once, and only then", () => {
    const { Kit, std } = kit();
    const made = [];
    std.game.cssText = (t) => { const x = { t, gone: false, remove() { x.gone = true; } }; made.push(x); return x; };
    const stop = Kit.use(std);
    Kit.h("div", null, "Jos\u00e9 \u0160koda", ["Ready"], 3, null);
    assert.equal(made.length, 0);
    Kit.h("div", null, ["\u042e\u0440\u0438\u0439"]);
    Kit.h(Kit.PlayerName, { name: "\u0410\u043d\u043d\u0430" });
    assert.equal(made.length, 1);
    assert.match(made[0].t, /MpF1Ru; src: url\("fonts\/RU\//);
    Kit.h(Kit.Value, { label: "\u3055\u304f\u3089" });
    assert.equal(made.length, 2);
    assert.match(made[1].t, /MpDisplayJp; src: url\("fonts\/JP\/NotoSansJP-Black/);
    assert.doesNotMatch(made.map((m) => m.t).join(), /font-family: (F1Font|DisplayFont|ParagraphFont)/, "the game's own fonts stay");
    stop();
    assert.ok(made.every((m) => m.gone));
    for (const m of css.matchAll(/font-family: ([^;]*);/g))
        assert.match(m[1], /^(F1Font, MpF1Ru, MpF1Jp|DisplayFont, MpDisplayRu, MpDisplayJp|ParagraphFont, MpParagraphRu, MpParagraphJp)$/);
});

test("a player's name never becomes markup or a key of the game", () => {
    const { Kit } = kit();
    assert.equal(Kit.model.richText("<img src=x> & \"A\""), "&lt;img src=x&gt; &amp; &quot;A&quot;");
    assert.equal(Kit.model.richText("[QUIT]"), "&#91;QUIT]");
});

test("the rule's mark moves by whole steps and fills by share, inside its ends", () => {
    const { Kit } = kit();
    const m = (p) => ({ ...Kit.model.markStyle(p) });
    assert.deepEqual(m({ at: 2, of: 4 }), { width: "25%", transform: "translateX(200%)" });
    assert.equal(m({ at: 9, of: 4 }).transform, "translateX(300%)");
    assert.equal(m({ value: 1.7 }).transform, "scaleX(1)");
    assert.equal(m({ value: "x", upright: true }).transform, "scaleY(0)");
    assert.equal(Kit.model.markStyle({}), null);
});

test("equal styles are the same object, so a redraw keeps what an animation set", () => {
    const { Kit, std } = kit();
    Kit.use(std);
    const draw = () => Kit.h(Kit.Title, { team: 3, style: { marginTop: "1vh" } }, "Hi");
    assert.ok(draw().props.style);
    assert.equal(draw().props.style, draw().props.style);
    assert.equal(find(draw(), has("mp-title-text")).props.style, find(draw(), has("mp-title-text")).props.style);
});

test("a label reaches the game's translator as literal text, its own keys as they are", () => {
    const { Kit } = kit();
    assert.equal(Kit.model.gameText("I'm ready"), "[STRING_LITERAL:Value=|I'm ready|]");
    assert.equal(Kit.model.gameText("[Alex] | x"), "[STRING_LITERAL:Value=|[Alex] / x|]");
    assert.equal(Kit.model.gameText("[SETTINGS]"), "[SETTINGS]");
    assert.equal(Kit.model.gameText(null), "");
});

test("the stylesheet keeps to what the game's UI engine can draw, and to the style rules", () => {
    assert.doesNotMatch(css, /display:\s*grid|var\([^()]*,|infinite|\bgap:/);
    assert.doesNotMatch(css, /border-radius:\s*[1-9]/);
    for (const m of css.matchAll(/--mp-(?:size|text)-[a-z]+:\s*([\d.]+)vh/g))
        assert.ok(Number(m[1]) >= 1.6, m[0]);
    const { Kit } = kit();
    for (const tone of Kit.TONES)
        for (const kind of ["tone", "fill", "icon"])
            assert.ok(css.includes(".mp-" + kind + "-" + tone + " "), kind + " " + tone);
});

// As the game's Preact does it: a part that goes leaves its outer element, with the style cleared, to the next part of its
// kind, and a style is written only when it is another object than the last one. Each opening is a component of its own.
function outer(draw) {
    const el = { style: {}, last: undefined };
    let up = null;
    return {
        el,
        draw() {
            up = up || { setState() { } };
            const { style } = draw(up).props;
            if (style !== el.last)
                el.style = { ...style };
            el.last = style;
        },
        close() {
            up = null;
            el.style = {};
        },
    };
}

test("a part keeps its picture, colour and size however often it is opened again", async () => {
    const { Kit, std } = kit({ modules: { ...GAME, ...PARTS } });
    Kit.use(std);
    await Kit.ready();
    const own = { marginTop: "1vh" };
    const parts = [
        ["Icon", { name: "checkmark" }, { backgroundImage: "url(img/icons/checkmark.svg)" }],
        ["Rule", { team: 1 }, { backgroundColor: "var(--team1)" }],
        ["Text", { team: 1, tinted: true }, { color: Kit.teamColour(1).text }],
        ["Panel", { width: "40vh", title: "A" }, { width: "40vh" }],
        ["InfoPanel", { width: "40vh", title: "A" }, { width: "40vh" }],
        ...["Header", "Tile", "Tabs", "Table", "IconButton", "Banner", "Title", "TeamMark", "PlayerName", "Row", "Button"]
            .map((name) => [name, { style: own, title: "A", label: "A", text: "A", name: "Ari", icon: "check", tabs: [], columns: [], rows: [] }, own]),
    ];
    for (const [name, props, style] of parts) {
        const part = outer((self) => Kit[name].call(self, { ...props }));
        for (let n = 1; n <= 4; n++) {
            part.draw();
            assert.deepEqual({ ...part.el.style }, style, name + " in opening " + n);
            part.el.style.moved = "by an animation";
            part.draw();
            assert.equal(part.el.style.moved, "by an animation", name + " drawn again while it is open");
            part.close();
        }
    }
});

test("a row that can be pressed keeps its style when it is opened again", async () => {
    let Pressed = null;
    const { Kit, std } = kit({ modules: { ...GAME, "common/components/Focusable": { decorate: (type) => { Pressed = type; return stock("PickRow"); } } } });
    Kit.use(std);
    await Kit.ready();
    const { props } = Kit.h(Kit.Row, { title: "A", style: { marginTop: "1vh" }, onSelect() {} });
    const part = outer((self) => ({ props: Pressed.prototype.render.call(self, props, {}).attributes }));
    for (let n = 1; n <= 3; n++) {
        part.draw();
        assert.equal(part.el.style.marginTop, "1vh", "opening " + n);
        part.close();
    }
});
