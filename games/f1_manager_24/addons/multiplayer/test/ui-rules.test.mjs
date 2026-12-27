// The rules every multiplayer screen module in ui/.../mp/ keeps, checked on the source and by mounting it.
// UI_RULES_ROOT points the same checks at another copy of the addon's ui folder.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";
import { createStage, loadModule } from "./ui-rules-stage.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const root = process.env.UI_RULES_ROOT || path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer");
const mp = path.join(root, "mp");

const SHARED = ["kit", "motion", "store", "native", "index", "frame", "teams", "place", "clock", "note", "words", "table"];
const LANES = ["again", "chat", "days", "deals", "finish", "here", "hub", "inbox", "keepteam", "link", "live", "loadlock", "menu", "nudge", "options", "orders", "ownsaves", "parts", "pause", "pitscreen", "popups", "race", "redflag", "replay", "season", "sound", "speed", "startwait", "strip", "targets", "tell", "together", "waiting", "without", "back", "news"];
const PREFIX = "games/f1_manager_24/addons/multiplayer/";
const ADDON = PREFIX + "ui/swofty/addons/swofty.f1m-multiplayer/";

export function tokens(source) {
    const out = [];
    const slashStartsRegex = /(?:^|[=(,:;!&|?{}[\]+\-*%<>~^]|\b(?:return|typeof|case|in|of|delete|void|throw|new|else|do))\s*$/;
    let i = 0;
    let line = 1;
    let code = "";
    const push = (type, text) => {
        out.push({ type, text, line });
        line += (text.match(/\n/g) || []).length;
        i += text.length;
        if (type !== "comment")
            code = (code + (type === "code" ? text : type === "string" ? "\"\"" : "0")).slice(-40);
    };
    while (i < source.length) {
        const rest = source.slice(i);
        let m;
        if ((m = /^\/\/[^\n]*|^\/\*[\s\S]*?\*\//.exec(rest)))
            push("comment", m[0]);
        else if ((m = /^"(?:\\[\s\S]|[^"\\\n])*"|^'(?:\\[\s\S]|[^'\\\n])*'/.exec(rest)))
            push("string", m[0]);
        else if ((m = /^`(?:\\[\s\S]|[^`\\])*`/.exec(rest)))
            push("template", m[0]);
        else if (rest[0] === "/" && slashStartsRegex.test(code) && (m = /^\/(?:\\.|\[(?:\\.|[^\]\\\n])*\]|[^/\\\n[])+\/[a-z]*/.exec(rest)))
            push("regex", m[0]);
        else if ((m = /^[A-Za-z_$][\w$]*|^\s+|^[\s\S]/.exec(rest)))
            push("code", m[0]);
    }
    return out;
}

const codeOnly = (list) => list.map((t) => (t.type === "code" ? t.text : t.type === "string" ? "\"\"" : t.type === "template" ? "``" : t.text.replace(/[^\n]/g, " "))).join("");
const lineAt = (text, at) => text.slice(0, at).split("\n").length;

function each(text, pattern, found) {
    const re = new RegExp(pattern.source, pattern.flags.includes("g") ? pattern.flags : pattern.flags + "g");
    let m;
    while ((m = re.exec(text)))
        found(m, lineAt(text, m.index));
}

export function lintJs(source, name) {
    const out = [];
    const add = (line, rule, text) => out.push({ line, rule, text });
    const list = tokens(source);
    const code = codeOnly(list);
    const rule = (pattern, id, text) => each(code, pattern, (m, line) => add(line, id, text || m[0].trim()));

    rule(/\b(?:let|const)\s+[\w$[{]/, "es5");
    rule(/=>/, "es5", "arrow function");
    rule(/\.\.\./, "es5", "spread or rest");
    rule(/\b(?:async\s+function|await\s)/, "es5");
    rule(/\bfor\s*\([^;)]*\bof\b/, "es5", "for of");
    rule(/\?\.(?!\d)|\?\?/, "es5", "?. or ??");
    rule(/^\s*(?:import|export)\b/m, "es5", "import or export");
    rule(/\bclass\s+\w+\s*\{/, "es5", "a class that extends nothing");
    list.filter((t) => t.type === "template").forEach((t) => add(t.line, "es5", "template string"));
    rule(/\bComponent\.(?:call|apply)\s*\(\s*this/, "component", "the game's Component is a class: calling it on this throws. Use a function, or class X extends Component");
    rule(/\b(?:setState|forceUpdate)\s*\(\s*function/, "preact", "the game's Preact takes no function here");
    rule(/\b(?:Fragment|useState|useEffect|useRef|useMemo|createRef|createContext|cloneElement)\b/, "preact", "not in the game's Preact");
    each(source, /\bh\(\s*["'](?:svg|path|circle|rect|g|line)["']/, (m, line) => add(line, "preact", "the game's Preact can't make SVG elements: " + m[0]));
    each(source, /style\s*:\s*\{[^}]*["']--[\w-]+["']\s*:/, (m, line) => add(line, "preact", "a CSS variable in a style object is never set by the game's Preact"));
    if (!/^\s*(?:"";?\s*)?define\s*\(\s*\[/.test(code))
        add(1, "amd", "the file is not define([...], function ...)");
    each(source, /\bdefine\s*\(\s*\[([^\]]*)\]/, (m, line) => (m[1].match(/["'][^"']+["']/g) || []).forEach((d) => {
        const dep = d.slice(1, -1);
        if (!/^\.\/[a-z]+$/.test(dep) && !/^(?:require|exports)$/.test(dep))
            add(line, "amd", "depends on " + dep + "; game modules come through std.game.require");
    }));

    each(code, /\.(?:innerHTML|outerHTML)\s*(?:\+?=)(?!=)\s*([^;\n]*)/, (m, line) => {
        if (m[1].trim() !== "\"\"")
            add(line, "html", m[0].trim());
    });
    rule(/\b(?:insertAdjacentHTML|dangerouslySetInnerHTML|createContextualFragment|document\.write)\b/, "html");
    rule(/\beval\s*\(|\bnew\s+Function\b/, "html");

    const pairs = [[/\bsetInterval\s*\(/, /\bclearInterval\s*\(/, "setInterval"], [/\bsetTimeout\s*\(/, /\bclearTimeout\s*\(/, "setTimeout"],
        [/\brequestAnimationFrame\s*\(/, /\bcancelAnimationFrame\s*\(/, "requestAnimationFrame"], [/\.addEventListener\s*\(/, /\.removeEventListener\s*\(/, "addEventListener"],
        [/\bstd\.(?:every|after|events\.on|game\.engine\.on|game\.data\.watch(?:Children)?|ui\.mount|css|game\.cssText|game\.hide)\s*\(/, /\bremove\b/, "a std handle"]];
    pairs.forEach(([make, undo, label]) => {
        const at = code.search(make);
        if (at >= 0 && !undo.test(code))
            add(lineAt(code, at), "lifetime", label + " is never removed in this file");
    });
    if (name !== "store") {
        rule(/\bnew\s+(?:XMLHttpRequest|WebSocket)\b|\bfetch\s*\(/, "store", "talks to the room itself; that is the store's work");
    }

    list.filter((t) => t.type === "string").forEach((t) => {
        const s = t.text.slice(1, -1);
        if (/\bversus\b/i.test(s))
            add(t.line, "words", "the mode is called Multiplayer Career: " + s);
        if (/\b(?:he|she|his|her|him)\b/i.test(s) && /\s/.test(s))
            add(t.line, "words", "players are they: " + s);
        if (/[\u2013\u2014]/.test(s))
            add(t.line, "words", "a long dash: " + s);
        if (/(?:^|[\s_-])(?:badge|pill|chip|card|tag-?box)s?(?:$|[\s_-])/i.test(s) && /mp-/.test(s))
            add(t.line, "look", "class " + s);
        if (/\binfinite\b/.test(s))
            add(t.line, "endless", s);
        if (/border-radius|display\s*:\s*(?:inline-)?grid|var\(\s*--[\w-]+\s*,/.test(s))
            add(t.line, "look", s);
    });
    each(source, /\b(borderRadius)\s*:\s*(?!0\b|["']0["'])|\bdisplay\s*:\s*["'](?:inline-)?grid/, (m, line) => add(line, "look", m[0]));
    each(source, /\bfontSize\s*[:=]\s*(?:\d|["'][\d.]+(?:px|pt)|[^,;}\n]*\+\s*["']px)/, (m, line) => add(line, "type", m[0]));
    return out;
}

// The corners of the game's own panels, buttons and tiles, in rem as its style sheets have them.
const GAME_CORNERS = /^(?:(?:0(?:rem|vh|px)?|0\.(?:1{9}|12{9}|16{8}7|2{10}|3{10}|4{10}|5|5{9}6|6{9}7|7{9}8|8{9}9)rem)(?:\s+|$))+(?:!important)?$/;
const KEPT_STILL = /^(?:width|height|(?:min|max)-(?:width|height)|top|left|right|bottom|margin.*|padding.*|flex.*|font-size|line-height|letter-spacing|border(?:-(?:top|left|right|bottom))?(?:-width)?|box-shadow|text-shadow|all)$/;
const GAME_PROPERTIES = new Set(("display opacity flex-direction width background-color height position color filter font-size justify-content align-items top margin-top background-image right left margin-left margin-bottom bottom flex background-size font-family padding transform margin-right text-transform animation-name animation-duration padding-top mask-image animation-timing-function padding-left background-repeat background-position pointer-events line-height margin text-shadow max-width animation-fill-mode overflow padding-right align-self animation-delay white-space min-width box-shadow text-align padding-bottom min-height max-height text-overflow transition animation align-content animation-iteration-count background-position-x background-position-y clip-path font-weight flex-wrap z-index transform-origin animation-direction visibility mask-size mask-repeat animation-play-state flex-shrink flex-grow flex-basis letter-spacing word-wrap overflow-wrap transition-timing-function transition-property transition-duration transition-delay text-decoration background cursor user-select box-sizing overflow-x overflow-y src unicode-range font-style border border-width border-style border-color border-radius").split(" "));

function cssBlocks(css) {
    const out = [];
    const walk = (from, to, context) => {
        let start = from;
        for (let i = from; i < to; i++) {
            if (css[i] === ";" && !context.rule) {
                start = i + 1;
                continue;
            }
            if (css[i] !== "{")
                continue;
            let depth = 1;
            let end = i + 1;
            while (end < to && depth) {
                if (css[end] === "{") depth++;
                if (css[end] === "}") depth--;
                end++;
            }
            const raw = css.slice(start, i);
            const head = raw.trim();
            const line = lineAt(css, start + raw.search(/\S|$/));
            if (/^@(?:keyframes|media|supports)/.test(head)) {
                out.push({ head, line, at: head.split(/\s+/)[0], body: "", bodyAt: i + 1 });
                walk(i + 1, end - 1, { inside: head });
            }
            else
                out.push({ head, line, inside: context.inside || "", body: css.slice(i + 1, end - 1), bodyAt: i + 1 });
            i = end - 1;
            start = end;
        }
    };
    walk(0, css.length, {});
    return out;
}

const seconds = (s) => (/ms$/.test(s) ? parseFloat(s) / 1000 : parseFloat(s));

export function lintCss(source) {
    const out = [];
    const css = source.replace(/\/\*[\s\S]*?\*\//g, (m) => m.replace(/[^\n]/g, " "));
    const add = (line, rule, text) => out.push({ line, rule, text });
    each(css, /var\(\s*--[\w-]+\s*,/, (m, line) => add(line, "var", "var() with a fallback: Gameface drops the whole declaration"));
    each(css, /@import|url\(\s*["']?https?:/, (m, line) => add(line, "load", m[0]));
    const blocks = cssBlocks(css);
    blocks.forEach((b) => {
        const frames = /^@keyframes/.test(b.inside || "");
        // Letters behind the game's own font change no text the game can draw itself.
        const letters = /^\s*font-family: (F1|Display|Paragraph)Font, Mp\1Ru, Mp\1Jp\s*$/;
        const onlyNames = b.body.split(";").every((d) => !d.trim() || /^\s*--(?:f1m-)?m[op]-/.test(d) || letters.test(d));
        if (!b.at && !frames && !onlyNames && !/^@font-face/.test(b.head))
            b.head.split(",").forEach((s) => {
                if (!/\.(?:f1m|mp)-/.test(s))
                    add(b.line, "scope", "reaches the game with no room: " + s.trim());
                if (/[.-](?:badge|pill|chip|card)s?\b/i.test(s))
                    add(b.line, "look", "class " + s.trim());
            });
        let at = 0;
        b.body.split(";").forEach((d) => {
            const line = lineAt(css, b.bodyAt + at + d.search(/\S|$/));
            at += d.length + 1;
            const m = /^\s*(-{0,2}[a-z][\w-]*)\s*:\s*([\s\S]+?)\s*$/i.exec(d);
            if (!m || m[1].startsWith("--"))
                return;
            const [, property, value] = m;
            if (/^display$/.test(property) && /grid/.test(value) || /^grid|^(?:place)-/.test(property))
                add(line, "flex", property + ": " + value);
            if (/radius/.test(property) && !GAME_CORNERS.test(value) && !(value === "50%" && /-lights?-/.test(b.head)))
                add(line, "corners", property + ": " + value);
            if (/^(?:font-size|font|line-height|letter-spacing)$/.test(property) && /[\d.]+p[xt]\b/.test(value))
                add(line, "type", property + ": " + value);
            if (/^animation(?:-iteration-count)?$/.test(property) && /\binfinite\b/.test(value))
                add(line, "endless", property + ": " + value);
            if (/^(?:animation|transition)(?:-duration)?$/.test(property)) {
                const times = (value.match(/(?:^|[\s,])[\d.]+m?s\b/g) || []).map((s) => seconds(s.replace(/[\s,]/g, "")));
                const name = (/^animation$/.test(property) && value.split(/\s+/)[0]) || (/animation-name\s*:\s*([\w-]+)/.exec(b.body) || [])[1];
                const holds = blocks.filter((k) => name && k.inside === "@keyframes " + name).every((k) => /^\s*opacity\s*:[^;]*;?\s*$/.test(k.body));
                if (times.some((s) => s > (name && holds ? 3 : 1.5)))
                    add(line, "long", property + ": " + value);
            }
            if (frames && KEPT_STILL.test(property))
                add(line, "motion", b.inside + " animates " + property);
            if (/^transition(?:-property)?$/.test(property))
                value.split(",").map((v) => v.trim().split(/\s+/)[0]).filter((v) => KEPT_STILL.test(v)).forEach((v) => add(line, "motion", "transition of " + v));
            if (property === "position" && /fixed|sticky/.test(value))
                add(line, "flex", property + ": " + value);
            const base = property.replace(/^border-(?:top|bottom|left|right).*/, "border");
            if (!GAME_PROPERTIES.has(base))
                out.push({ line, rule: "unproven", text: property + " is in none of the game's own stylesheets", soft: true });
        });
    });
    return out;
}

export function foreign(lane, changed) {
    const own = lane === "integrate" ? null : [
        new RegExp("^" + ADDON.replace(/[.]/g, "\\.") + "mp/" + lane + "\\.(?:js|css)$"),
        new RegExp("^" + PREFIX + "test/ui-" + lane + "(?:[.-][\\w.-]+)?\\.m?js$"),
    ];
    if (lane === "review")
        own.push(new RegExp("^" + PREFIX + "test/ui-rules(?:-stage)?(?:\\.test)?\\.mjs$"));
    if (lane === "store")
        own.push(new RegExp("^" + PREFIX + "test/(?:fixtures|rooms|preview)/"));
    return own ? changed.filter((f) => !own.some((re) => re.test(f))) : [];
}

test("the stage sees what a screen leaves behind", async () => {
    const stage = createStage({ room: { screen: "hub" } });
    const { std } = stage;
    const clean = stage.left();
    const strip = std.ui.mount("hub.top", (p) => std.h("div", { onClick: () => null }, "seen " + p.tick), {}, { live: false });
    assert.equal(stage.text(), "seen 0");
    strip.update({});
    assert.equal(stage.text(), "seen 1");
    stage.go("weekend");
    assert.equal(stage.text(), "", "drawn only on its own screen");
    stage.go("hub");
    const off = [strip, std.every(1000, () => null), std.events.on("screen", () => null), std.css("a.css")];
    stage.context.setInterval(() => null, 1000);
    stage.context.window.addEventListener("keydown", () => null);
    const row = await (async () => { const p = std.game.require("project/components/Row"); await stage.run(10); return p; })();
    row.Row.prototype.render = () => null;
    row.Other = 1;
    assert.equal((await stage.idle(10000)).timers, 20);
    off.forEach((o) => o.remove());
    const left = stage.left();
    assert.deepEqual([left.timers, left.handles, left.listeners, left.patched],
        [["interval"], [], 1, ["project/components/Row.Row.prototype.render", "project/components/Row.Other"]]);
    assert.equal(left.body, clean.body);
    assert.deepEqual(stage.errors, []);
});

const say = (file, list) => list.map((p) => file + ":" + p.line + " [" + p.rule + "] " + p.text).join("\n");
const files = fs.existsSync(mp) ? fs.readdirSync(mp).sort() : [];
const scripts = files.filter((f) => f.endsWith(".js"));
const sheets = files.filter((f) => f.endsWith(".css"));
const read = (f) => fs.readFileSync(path.join(mp, f), "utf8");

test("the checks see what they should and leave good code alone", () => {
    const bad = (src, rule, name) => assert.ok(lintJs("define([], function () {\n" + src + "\n});", name).some((p) => p.rule === rule && p.line >= 2), rule + " missed in: " + src);
    bad("var f = () => 1;", "es5");
    bad("const a = 1;", "es5");
    bad("var s = `x`;", "es5");
    bad("f(...a);", "es5");
    bad("var a = b?.c;", "es5");
    bad("function A(p) { Component.call(this, p); }", "component");
    bad("this.setState(function (s) { return s; });", "preact");
    bad("h(\"div\", { style: { \"--team\": 1 } });", "preact");
    bad("h(\"svg\", null);", "preact");
    bad("el.innerHTML = name;", "html");
    bad("el.innerHTML = \"<b>\" + name;", "html");
    bad("setInterval(f, 5);", "lifetime");
    bad("el.addEventListener(\"x\", f);", "lifetime");
    bad("var x = new XMLHttpRequest();", "store");
    bad("h(\"div\", { style: { borderRadius: \"4px\" } });", "look");
    bad("h(\"div\", { style: { fontSize: \"12px\" } });", "type");
    bad("h(\"div\", { className: \"mp-chat-badge\" });", "look");
    bad("var t = \"Waiting for his team\";", "words");
    assert.deepEqual(lintJs("define([\"./kit\"], function (Kit) {\n// it's => `fine`\nvar re = /[/`]=>/g, a = 4 / 2 / 1;\nclass A extends Component { render() { return null; } }\nel.innerHTML = \"\";\nel.textContent = name;\nvar t = setTimeout(f, 5); clearTimeout(t);\n});"), []);

    const sheet = (src, rule) => assert.ok(lintCss("\n" + src).some((p) => p.rule === rule && p.line === 2), rule + " missed in: " + src);
    sheet(".mp-a { color: var(--f1Red, red); }", "var");
    sheet(".mp-a { display: grid; }", "flex");
    sheet(".mp-a { border-top-left-radius: 1vh; }", "corners");
    sheet(".mp-a { border-radius: 50%; }", "corners");
    sheet(".mp-a { border-radius: 2rem; }", "corners");
    sheet(".mp-a { border-radius: 0.3rem; }", "corners");
    assert.deepEqual(lintCss(".mp-a { border-radius: 0.3333333333rem; }\n.mp-b { border-radius: 0.6666666667rem 0.6666666667rem 0 0; }\n.mp-c { border-top-left-radius: 0.1222222222rem; border-bottom-left-radius: 0; }"), []);
    assert.deepEqual(lintCss(".mp-lights-one { border-radius: 50%; }"), []);
    sheet(".mp-a { animation: x 1s linear infinite; }", "endless");
    sheet(".mp-a { animation: x 4s; }", "long");
    sheet(".mp-a { animation: x 2s; } @keyframes x { 0% { transform: none; } }", "long");
    sheet(".mp-a { font-size: 14px; }", "type");
    sheet(".mp-a { transition: width 200ms; }", "motion");
    sheet("@keyframes mp-x { from { height: 0; } }", "motion");
    sheet(".TeamLogo_root { opacity: 0; }", "scope");
    sheet(".Notification_title { font-family: DisplayFont, MpDisplayRu, MpDisplayJp; opacity: 0; }", "scope");
    assert.deepEqual(lintCss(".Notification_title { font-family: DisplayFont, MpDisplayRu, MpDisplayJp; }"), []);
    assert.deepEqual(lintCss("/* grid */\nbody { --mp-ink: #15151E; }\n.mp-a, .mp-b .TeamLogo_root { border-radius: 0; font-size: 2vh; animation: mp-x 200ms ease-out; border: 1px solid var(--f1Red); }\n@keyframes mp-x { from { opacity: 0; transform: none; } to { opacity: 1; } }"), []);
});

test("a lane's branch touches only that lane's files", () => {
    assert.deepEqual(foreign("chat", [ADDON + "mp/chat.js", ADDON + "mp/chat.css", PREFIX + "test/ui-chat.test.mjs"]), []);
    assert.deepEqual(foreign("chat", [ADDON + "main.js", ADDON + "mp/kit.js", ADDON + "mp/chat2.js"]).length, 3);
    if (process.env.UI_RULES_ROOT)
        return;
    const git = (...args) => execFileSync("git", args, { cwd: here, encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] }).trim();
    let lane = null;
    let changed = [];
    try {
        lane = (/^feat\/f1m-ui-([a-z]+)$/.exec(git("rev-parse", "--abbrev-ref", "HEAD")) || [])[1];
        if (lane)
            changed = git("diff", "--name-only", "origin/fix/mp7-f1m-core...HEAD").split("\n").filter(Boolean);
    } catch {
        return;
    }
    if (lane)
        assert.deepEqual(foreign(lane, changed), [], "files of another lane");
});

test("every file in mp/ belongs to a lane", () => {
    const known = SHARED.concat(LANES);
    assert.deepEqual(files.filter((f) => !known.includes(f.replace(/\.(?:js|css)$/, ""))), []);
});

for (const file of scripts)
    test("source rules: " + file, () => {
        const list = lintJs(read(file), file.slice(0, -3));
        assert.equal(list.length, 0, "\n" + say(file, list));
    });

for (const file of sheets)
    test("style rules: " + file, (t) => {
        const list = lintCss(read(file));
        const soft = list.filter((p) => p.soft);
        if (soft.length)
            t.diagnostic(say(file, soft));
        const hard = list.filter((p) => !p.soft);
        assert.equal(hard.length, 0, "\n" + say(file, hard));
    });

test("no two lanes style the same class or name the same keyframes", () => {
    const seen = {};
    const twice = [];
    sheets.forEach((file) => {
        const own = {};
        cssBlocks(read(file).replace(/\/\*[\s\S]*?\*\//g, "")).forEach((b) => {
            if (/^@keyframes/.test(b.inside || ""))
                return;
            (/^@keyframes/.test(b.head) ? [b.head] : b.head.split(",")).forEach((s) => { own[s.trim()] = true; });
        });
        Object.keys(own).forEach((s) => {
            if (seen[s])
                twice.push(s + " in " + seen[s] + " and " + file);
            seen[s] = file;
        });
    });
    assert.deepEqual(twice, []);
});

const stories = (() => {
    const at = process.env.UI_RULES_ROOMS || path.join(here, "rooms");
    const list = { "no room": { now: 1800000000, screen: "mainmenu", doc: { room: null } } };
    if (fs.existsSync(at))
        fs.readdirSync(at).filter((f) => f.endsWith(".json")).sort().forEach((f) => { list[f.slice(0, -5)] = JSON.parse(fs.readFileSync(path.join(at, f), "utf8")); });
    return list;
})();

for (const file of scripts.filter((f) => LANES.includes(f.slice(0, -3)))) {
    const lane = file.slice(0, -3);
    const needs = ["store", ...(/define\s*\(\s*\[([^\]]*)\]/.exec(read(file)) || ["", ""])[1].match(/\.\/\w+/g)?.map((d) => d.slice(2)) || []];
    const missing = needs.filter((n) => !scripts.includes(n + ".js"));
    if (missing.length) {
        test(lane + " mounts and goes away again", { skip: "waits for mp/" + missing.join(".js, mp/") + ".js" }, () => { });
        continue;
    }

    test("the module of " + lane + " has the agreed shape", () => {
        const m = loadModule(mp, lane, createStage({ room: stories["no room"] }));
        assert.equal(m.id, lane);
        assert.equal(typeof m.mount, "function");
        assert.equal(typeof m.model, "object");
    });

    test(lane + " mounts and goes away again in every room", async (t) => {
        const names = Object.keys(stories);
        const cost = [];
        for (const name of names)
            await t.test(name, async () => {
                const stage = createStage({ room: stories[name] });
                const m = loadModule(mp, lane, stage);
                const before = stage.left();
                const off = m.mount(stage.std, stage.store, stage.act);
                assert.equal(typeof off, "function", "mount gives a function that removes everything");
                await stage.run(6000);
                stage.set(stories[names[(names.indexOf(name) + 1) % names.length]]);
                await stage.run(3000);
                for (const screen of ["mainmenu", "hub", "weekend", "other"]) {
                    stage.go(screen);
                    await stage.run(1000);
                }
                stage.go(stories[name].screen || "hub");
                stage.set(stories[name]);
                await stage.run(12000);
                const busy = await stage.idle(10000);
                off();
                off();
                await stage.run(5000);
                assert.deepEqual(stage.errors, [], "errors");
                assert.deepEqual(stage.left(), before, "left behind");
                assert.equal(busy.frames, 0, "still asks for frames when nothing changes");
                assert.ok(busy.timers <= 40, busy.timers + " timer calls in 10 s with nothing to do");
                cost.push(name + " " + busy.timers + "/" + busy.layout);

                const quick = createStage({ room: stories[name] });
                const early = loadModule(mp, lane, quick);
                const empty = quick.left();
                early.mount(quick.std, quick.store, quick.act)();
                await quick.run(5000);
                assert.deepEqual(quick.errors, [], "errors when it goes away at once");
                assert.deepEqual(quick.left(), empty, "left behind when it goes away before the game's modules arrive");
            });
        const working = cost.filter((c) => !c.endsWith(" 0/0"));
        if (working.length)
            t.diagnostic("timer calls/layout reads in 10 s with nothing changing: " + working.join(", "));
    });
}
