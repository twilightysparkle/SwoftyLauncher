// Where everything of ours stands in the race view, computed from the style files that ship, beside the boxes of the game's
// own parts. Nothing that can be on screen together may touch. UI_RULES_ROOT points the check at another copy of the addon's ui folder.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";
import { placeIn } from "./place-module.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const root = process.env.UI_RULES_ROOT || path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer");
const SIZES = [[1280, 720], [1280, 800], [1920, 1080], [2560, 1080], [2560, 1440], [3440, 1440]];

function sheet(file) {
    const out = {};
    const text = fs.readFileSync(file, "utf8").replace(/\/\*[\s\S]*?\*\//g, "").replace(/@keyframes[^{]*\{(?:[^{}]*\{[^{}]*\})*[^{}]*\}/g, "");
    for (const [, names, body] of text.matchAll(/([^{}]+)\{([^{}]*)\}/g))
        for (const name of names.split(","))
            for (const [, key, value] of body.matchAll(/([\w-]+)\s*:\s*([^;]+)/g))
                (out[name.trim()] ||= {})[key] = value.trim();
    return out;
}

const own = Object.assign({}, ...["main", "mp/link", "mp/race", "mp/chat", "mp/speed", "mp/live", "mp/finish"].map((f) => sheet(path.join(root, f + ".css"))));
const core = sheet(path.join(here, "../../../core/css/core.css"));

// The later rule wins, and one that isn't there changes nothing.
const rule = (...names) => Object.assign({}, ...names.map((n) => own[n]));

function layout(W, H) {
    const rem = Math.min(W / 1920, H / 1080) * 18;
    const px = rem / 18;
    const len = (value, or = 0) => {
        if (value === undefined)
            return or;
        const [, n, unit] = /^(-?[\d.]+)(rem|vh|vw|)$/.exec(value) || assert.fail("no length: " + value);
        return n * { rem, vh: H / 100, vw: W / 100, "": 1 }[unit];
    };
    const mid = (width, top, height) => [(W - width) / 2, top, (W + width) / 2, top + height];
    const need = (r, key) => len(r[key] ?? assert.fail("no " + key));
    const top = need(core[".swofty-area-top"], "top");
    const bottom = need(core[".swofty-area-bottom"], "bottom");
    const BANNER = 3.3333 * rem;

    // Text widths were measured with the game's fonts at 1080p, for the longest texts there are.
    const strip = (cls, width = 1400) => {
        const r = rule(".f1m-mp-line", cls);
        const [padY, padX] = r.padding.split(" ").map((v) => len(v));
        const max = len(r["max-width"]);
        const inner = max - 2 * padX;
        const rows = Math.ceil(width * px / inner);
        const tall = 2 * padY + len(r["border-top"].split(" ")[0]) + rows * len(r["font-size"]) * r["line-height"];
        return mid(Math.min(max, width * px + 2 * padX), top + len(r["margin-top"]), Math.min(tall, len(r["max-height"], Infinity)));
    };
    const link = (cls) => {
        const r = rule(".f1m-link", cls);
        return mid(Math.min(len(r["max-width"]), 651 * px), top + len(r["margin-top"]), BANNER);
    };
    const square = (cls, size = 2.7778) => {
        const r = rule(cls);
        return [W - need(r, "right") - size * rem, need(r, "top"), W - need(r, "right"), need(r, "top") + size * rem];
    };
    const speed = (height, ...cls) => {
        const low = H - need(rule(".f1m-speed", ...cls), "bottom");
        return mid(524 * px, low - height * rem, height * rem);
    };
    // A column in the whole view's area, which grows up from its lower edge.
    const chat = (cls, height, more) => {
        const r = more ? rule(cls, more) : rule(cls);
        const low = H - need(r, "bottom");
        return [need(r, "left"), low - (height === undefined ? need(r, "max-height") : height * rem), need(r, "left") + need(r, "width"), low];
    };
    const row = (raised) => {
        const r = rule(".mp-live-line");
        const lift = raised ? len(/-([\d.]+rem)/.exec(own[".mp-live-line-raised"].transform)[1]) : 0;
        const low = H - bottom - need(r, "margin-bottom") - lift;
        return mid(need(r, "max-width"), low - 2.8889 * rem, 2.8889 * rem);
    };
    const least = (cls, width) => Math.min(len(rule(cls)["max-width"], Infinity), width * px);
    const flag = strip(".f1m-mp-line-low");
    const stops = rule(".f1m-mp-skips");
    const rc = rule(".mp-rc-panel");
    const right = W - 2.2222 * rem;

    return {
        "our line": flag,
        "no stop buttons": mid(545 * px + 1.6 * H / 100, flag[3] + len(stops["margin-top"]), 2.1111 * rem),
        "our line over a page": strip(".f1m-mp-line-page", 600),
        "link line": link(".f1m-link-low"),
        "link line over a page": link(".f1m-link-page"),
        "race control message": mid(least(".mp-rc-place .RaceControlNotification_root", 1259), need(rule(".mp-rc-place"), "padding-top"), BANNER),
        "finish message": mid(least(".f1m-finish-banner .RaceControlNotification_root", 1259), need(rule(".f1m-finish-banner"), "top"), BANNER),
        "chat button": square(".mp-chat-entry-race"),
        "race control button": square(".mp-rc-entry"),
        // Its list, and 8rem for the heading, the way back and the buttons.
        "race control panel": [need(rc, "left"), need(rc, "top"), need(rc, "left") + 38 * rem, need(rc, "top") + need(rule(".mp-rc-list"), "max-height") + 8 * rem],
        "chat panel": chat(".mp-chat-panel-race"),
        "chat players": chat(".mp-chat-panel-race", undefined, ".mp-chat-panel-players"),
        // Three messages of two lines each.
        "chat message": chat(".mp-chat-live", 3 * 5.3),
        "chat typing row": chat(".mp-chat-quick"),
        "speed suggestions": speed(7.45),
        "speed row over a page": speed(2.3333, ".f1m-speed-page"),
        "live line": row(false),
        "live line, paused": row(true),

        "game: tower": [2.2222 * rem, 2.2222 * rem, 17.45 * rem, 40.1 * rem],
        "game: banner": mid(438 * px, 2.2222 * rem, BANNER),
        "game: fastest lap": mid(55.5556 * rem, 2.2222 * rem, 3.8889 * rem),
        "game: replay": mid(40.1111 * rem, 2.6667 * rem, 5 * rem),
        "game: toasts": mid(45.5556 * rem, 3.8889 * rem, 3.4444 * rem),
        "game: right column": [right - 18.8889 * rem, 2.2222 * rem, right, 36 * rem],
        "game: driver 1": [2.2222 * rem, H - 16 * rem, 35.5556 * rem, H - 2.2222 * rem],
        "game: driver 2": [W - 35.5556 * rem, H - 16 * rem, right, H - 2.2222 * rem],
        "game: controls": mid(444 * px, H - 4.4444 * rem, 2.2222 * rem),
        "game: hide UI": mid(60 * rem, H - 8.2222 * rem, 2.6667 * rem),
        "game: data page": mid(102.2222 * rem, 7.6667 * rem, 39.4444 * rem),
        "game: strategy page": mid(102.2222 * rem, 7.7778 * rem, 44.4444 * rem),
    };
}

const FRAME = ["game: tower", "game: right column", "game: driver 1", "game: driver 2", "game: controls", "chat button"];
const PAGES = ["game: data page", "game: strategy page"];
const TOPS = ["game: banner", "game: fastest lap", "game: replay", "game: toasts", "race control message"];
const LINES = ["our line", "link line"];
const LOW = ["speed suggestions", "game: hide UI"];

// What can be there together. Each list in a list has one of its boxes at a time. No message of
// the chat shows while race control is open, and the finish message is away while that is.
const SCENES = {
    "the race": [FRAME, [TOPS], [LINES], [["finish message"]], [["chat message", "chat typing row"]], LOW, ["race control button"]],
    "the race without suggestions, running": [FRAME, [TOPS], [LINES], ["live line"], [["chat message", "chat typing row"]]],
    "the race without suggestions, paused": [FRAME, [TOPS], [LINES], ["live line, paused", "game: hide UI"], [["chat message", "chat typing row"]]],
    "a red flag at a guest": [FRAME, [TOPS], ["our line", "no stop buttons"], [["chat message", "chat typing row"]], LOW],
    "the race control panel": [FRAME, [TOPS], [LINES], ["race control panel"], LOW],
    "the chat panel": [FRAME, [TOPS], [LINES], [["finish message"]], [["chat panel", "chat players"], "race control button"], LOW],
    "the chat panel, a red flag at a guest": [FRAME, [TOPS], ["our line", "no stop buttons"], [["chat panel", "chat players"], "race control button"], LOW],
    "the chat panel without suggestions, running": [FRAME, [TOPS], [LINES], [["chat panel", "chat players"], "race control button", "live line"]],
    "the chat panel without suggestions, paused": [FRAME, [TOPS], [LINES], [["chat panel", "chat players"], "race control button", "live line, paused", "game: hide UI"]],
    "a page of the game, trouble": [["game: controls", "chat button"], [PAGES], [["our line over a page", "link line over a page"]], ["speed row over a page"]],
    "a page of the game, a message": [["game: controls", "chat button"], [PAGES], [["race control message", "game: banner"]], ["speed row over a page"]],
};

function touching(boxes, scene) {
    const parts = scene.flat().flatMap((p) => (Array.isArray(p) ? [p] : [[p]]));
    const out = [];
    const game = (part) => part.startsWith("game: ");
    parts.forEach((some, i) => parts.slice(i + 1).forEach((others) => some.forEach((a) => others.forEach((b) => {
        const [p, q] = [boxes[a] || assert.fail(a), boxes[b] || assert.fail(b)];
        const wide = Math.min(p[2], q[2]) - Math.max(p[0], q[0]);
        const tall = Math.min(p[3], q[3]) - Math.max(p[1], q[1]);
        if (wide > 0.5 && tall > 0.5 && !(game(a) && game(b)))
            out.push(a + " and " + b + ": " + Math.round(wide) + " x " + Math.round(tall));
    }))));
    return out;
}

for (const [W, H] of SIZES)
    for (const [name, scene] of Object.entries(SCENES))
        test("nothing touches at " + W + " x " + H + ": " + name, () => {
            const boxes = layout(W, H);
            assert.deepEqual(touching(boxes, scene), []);
            for (const part of scene.flat(3))
                assert.ok(boxes[part][0] >= 0 && boxes[part][1] >= 0 && boxes[part][2] <= W && boxes[part][3] <= H, part + " leaves the screen");
        });

function page(...classes) {
    return { querySelector: (what) => (what.split(", ").some((w) => classes.includes(w)) ? { firstElementChild: null } : null) };
}

test("which view the race is in", () => {
    const std = { screen: { current: "weekend" } };
    assert.equal(placeIn({ document: page() }).view(std), "race");
    assert.equal(placeIn({ document: page(".DataViewContent_root") }).view(std), "page");
    assert.equal(placeIn({ document: page(".StrategyView_root") }).view(std), "page");
    assert.equal(placeIn({ document: page(".NotificationsContainer_root.hideUI") }).view(std), "hidden");
    assert.equal(placeIn({ document: page(".DataViewContent_root") }).view({ screen: { current: "hub" } }), null);
    assert.equal(placeIn().view(std), "race");
});

test("the page's own line: trouble, then what must be heard, then the link's words, then a pause", () => {
    const may = (kind, where, { link = null, host = false, up = [] } = {}) => {
        const place = placeIn({ document: page(...up) });
        place.claim("strip", kind === "trouble" ? "trouble" : ["line", "stands"].includes(kind) ? "line" : "must");
        place.claim("link", link);
        let main = null;
        vm.runInNewContext(fs.readFileSync(path.join(root, "main.js"), "utf8"), { define: (_d, f) => { main = f({}, {}, {}, place); }, setTimeout, clearTimeout });
        return main.stripMay(kind, where, host);
    };
    const kinds = ["trouble", "problem", "flag", "line", "stands"];
    const said = (where, more) => kinds.filter((k) => may(k, where, more));
    assert.deepEqual(said("race"), kinds);
    assert.deepEqual(said("race", { link: "note" }), ["trouble", "problem", "flag"]);
    assert.deepEqual(said("race", { link: "trouble" }), []);
    assert.deepEqual(said("page"), ["trouble", "stands"]);
    assert.deepEqual(said("page", { up: [".Notification_root"] }), []);
    assert.deepEqual(said("hidden"), ["trouble", "flag", "stands"], "a guest has to answer the red flag");
    assert.deepEqual(said("hidden", { host: true }), ["trouble", "stands"]);
    assert.deepEqual(said(null), kinds);
    assert.equal(may(null, "race"), false);
});
