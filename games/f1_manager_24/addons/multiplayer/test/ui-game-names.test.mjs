// The game's loader tells names apart by case, the files under them do not: a name in another spelling loads a second copy
// that nobody sees, without an error. So every name asked of the game is held against the names the game itself uses.
// game-names.json has only those. After asking for a new one, write it anew from the game's own files:
//   F1M_GAME_UI=<UIGameface folder> F1M_WRITE_NAMES=1 node --test test/ui-game-names.test.mjs
// Which only takes names that exist. With F1M_GAME_UI alone the list itself is held against the game.
import { test } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const list = path.join(here, "game-names.json");
const roots = [path.join(here, "../ui"), path.join(here, "../../../core")];
const GAME = process.env.F1M_GAME_UI;

function files(dir, end) {
    return fs.readdirSync(dir, { recursive: true }).map((f) => path.join(dir, String(f)).replaceAll("\\", "/")).filter((f) => f.endsWith(end)).sort();
}

// The names in one script: whole, or a named start and the rest. `open` are those only known while it runs.
function namesIn(text) {
    const names = new Set(), open = new Set();
    const starts = new Map([...text.matchAll(/\b(\w+)\s*=\s*"((?:project|common)\/[^"]*\/)"/g)].map((m) => [m[1], m[2]]));
    for (const m of text.matchAll(/(\w+\s*=\s*)?["'`]((?:project|common)\/[^"'`]*)["'`](\s*\+)?/g)) {
        if (m[3] || m[2].includes("${"))
            open.add(m[2]);
        else if (!m[2].endsWith("/"))
            names.add(m[2]);
        else if (!m[1])
            open.add(m[2]);
    }
    for (const [name, start] of starts)
        for (const m of text.matchAll(new RegExp("\\b" + name + "\\s*\\+\\s*(?:\"([^\"]*)\"(\\s*\\+)?)?", "g"))) {
            if (m[1] && !m[2])
                names.add(start + m[1]);
            else
                open.add(start + (m[1] || ""));
        }
    return { names, open };
}

const asked = new Map(), unread = [];
for (const file of roots.flatMap((r) => files(r, ".js"))) {
    const found = namesIn(fs.readFileSync(file, "utf8"));
    const short = path.relative(path.join(here, "../../.."), file).replaceAll("\\", "/");
    for (const n of found.names)
        asked.set(n, [...(asked.get(n) || []), short]);
    for (const n of found.open)
        unread.push(path.basename(short) + ": " + n);
}

function ofGame() {
    const js = path.join(GAME, "js").replaceAll("\\", "/"), css = path.join(GAME, "css").replaceAll("\\", "/");
    const modules = new Set();
    for (const file of files(js, ".js"))
        for (const m of fs.readFileSync(file, "utf8").matchAll(/\bdefine\(\s*(?:"[^"]*",\s*)?\[([^\]]*)\]/g))
            for (const [, id] of m[1].matchAll(/"([^"]+)"/g))
                modules.add(id.startsWith(".") ? path.posix.join(path.posix.dirname(path.posix.relative(js, file)), id) : id);
    return { modules, styles: new Set(files(css, ".css").map((f) => path.posix.relative(css, f).slice(0, -4))) };
}

if (GAME && process.env.F1M_WRITE_NAMES) {
    const game = ofGame(), of = (set) => [...asked.keys()].filter((n) => set.has(n)).sort();
    const modules = of(game.modules);
    fs.writeFileSync(list, JSON.stringify({ modules, styles: of(game.styles).filter((n) => !modules.includes(n)) }, null, 4) + "\n");
}
const known = JSON.parse(fs.readFileSync(list, "utf8"));
const all = new Set([...known.modules, ...known.styles]);

test("every name asked of the game is one the game has, letter for letter", () => {
    assert.ok(asked.size > 100, "the scripts are read");
    const wrong = [...asked].filter(([n]) => !all.has(n)).map(([n, where]) => {
        const right = [...all].find((k) => k.toLowerCase() === n.toLowerCase());
        return n + " in " + where.join(", ") + (right ? ", the game says " + right : "");
    });
    assert.deepEqual(wrong, []);
});

test("no name is put together while it runs, where this cannot read it", () => {
    // Both spellings on purpose: it keeps the dialog from the link screen.
    assert.deepEqual(unread, ["index.js: project/modules/"]);
});

test("a wrong letter, a joined name and a name made while it runs are seen", () => {
    const found = namesIn('var A = "project/x/"; get(A + "One"); get("common/Two"); get(A + id); get("project/y/" + id);');
    assert.deepEqual([...found.names].sort(), ["common/Two", "project/x/One"]);
    assert.deepEqual([...found.open].sort(), ["project/x/", "project/y/"]);
    assert.ok(!all.has("project/modules/raceWeekend/PresessionView"), "the file's spelling is not the game's");
});

test("the list has only names of the game", { skip: !GAME && "F1M_GAME_UI is not set" }, () => {
    const game = ofGame();
    assert.deepEqual(known.modules.filter((n) => !game.modules.has(n)), []);
    assert.deepEqual(known.styles.filter((n) => !game.styles.has(n)), []);
});
