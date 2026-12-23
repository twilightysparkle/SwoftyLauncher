// Each of the game's pages is a script that draws itself into the body as soon as it is loaded, and many of the game's
// modules load one of them. Asked for on another page, such a module draws a second, empty page over the one that is up:
// the career's home over the main menu, say. game-pages.json has, for each page, every name that ends there.
// To write it anew from the game's own files:
//   F1M_GAME_UI=<UIGameface folder> F1M_WRITE_NAMES=1 node --test test/ui-pages.test.mjs
// With F1M_GAME_UI alone the list itself is held against the game.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { createStage, loadModule } from "./ui-rules-stage.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const mp = path.join(here, "../ui/swofty/addons/swofty.f1m-multiplayer/mp");
const list = path.join(here, "game-pages.json");
const GAME = process.env.F1M_GAME_UI;
const PAGES = {
    Frontend: { screen: "mainmenu", starts: ["project/modules/frontend/FrontendModule"] },
    TeamManagement: { screen: "hub", starts: ["project/modules/teamManagement/TeamManagementModule"] },
    RaceWeekend: { screen: "weekend", starts: ["project/modules/raceWeekend/RaceWeekendModule"] },
};

// The loader tells names apart by case, the files do not, so they are compared without it.
function ofGame() {
    const js = path.join(GAME, "js").replaceAll("\\", "/");
    const users = new Map(), names = new Map();
    const key = (id) => { const k = id.toLowerCase(); names.set(k, (names.get(k) || new Set()).add(id)); return k; };
    for (const file of fs.readdirSync(js, { recursive: true }).map((f) => String(f).replaceAll("\\", "/")).filter((f) => f.endsWith(".js")))
        for (const m of fs.readFileSync(path.join(js, file), "utf8").matchAll(/\bdefine\(\s*(?:"([^"]*)",\s*)?\[([^\]]*)\]/g)) {
            const id = m[1] || file.slice(0, -3);
            const user = key(id);
            for (const [, d] of m[2].matchAll(/"([^"]+)"/g)) {
                const used = key(d.startsWith(".") ? path.posix.join(path.posix.dirname(id), d) : d);
                users.set(used, (users.get(used) || new Set()).add(user));
            }
        }
    const apps = [...names.keys()].filter((k) => k.startsWith("project/apps/"));
    const closing = (from) => {
        const found = new Set(), open = from.map((id) => id.toLowerCase());
        while (open.length) {
            const k = open.pop();
            if (!found.has(k)) {
                found.add(k);
                open.push(...(users.get(k) || []));
            }
        }
        return [...found].flatMap((k) => [...(names.get(k) || [])]).sort();
    };
    const out = Object.fromEntries(Object.entries(PAGES).map(([page, p]) => [page, closing(["project/apps/" + page + "App", ...p.starts])]));
    out.other = closing(apps.filter((k) => !Object.keys(PAGES).some((page) => k === "project/apps/" + page.toLowerCase() + "app")));
    return out;
}

if (GAME && process.env.F1M_WRITE_NAMES)
    fs.writeFileSync(list, JSON.stringify(ofGame(), null, 4) + "\n");
const ends = JSON.parse(fs.readFileSync(list, "utf8"));

const forbidden = (page) => new Map(Object.keys(ends).filter((p) => p !== page).flatMap((p) => ends[p].map((id) => [id.toLowerCase(), p])));

const rooms = fs.readdirSync(path.join(here, "rooms")).filter((f) => f.endsWith(".json")).sort()
    .map((f) => [f.slice(0, -5), JSON.parse(fs.readFileSync(path.join(here, "rooms", f), "utf8"))]);

function modules() {
    return loadModule(mp, "index", createStage({})).MODULES.map((m) => m.id);
}

async function askedOn(page, id, room) {
    const stage = createStage({ room, screen: PAGES[page].screen });
    assert.equal(stage.std.screen.view, page);
    const asked = new Set();
    const std = Object.freeze({ ...stage.std,
        game: Object.freeze({ ...stage.std.game, require: (name) => { asked.add(name); return stage.std.game.require(name); } }) });
    const off = loadModule(mp, id, stage).mount(std, stage.store, stage.act);
    await stage.run(3000);
    if (typeof off === "function")
        off();
    return asked;
}

for (const page of Object.keys(PAGES))
    test("on the " + page + " page no screen asks for what draws another page", async () => {
        const never = forbidden(page);
        const wrong = new Set();
        let asked = 0;
        for (const id of modules())
            for (const [, room] of rooms)
                for (const name of await askedOn(page, id, room)) {
                    asked += 1;
                    if (never.has(name.toLowerCase()))
                        wrong.add(id + " asks for " + name + ", which draws " + never.get(name.toLowerCase()));
                }
        assert.ok(asked > 0, "what the screens ask for is seen");
        assert.deepEqual([...wrong], []);
    });

test("the list knows the modules that opened the career's home over the main menu", () => {
    const never = forbidden("Frontend");
    for (const id of ["project/data/TeamManagementData", "project/modules/teamManagement/TimeProgressionPanel", "project/modules/raceWeekend/RaceView"])
        assert.ok(never.has(id.toLowerCase()), id);
    assert.ok(!never.has("project/modules/frontend/mainmenu"));
    assert.ok(!forbidden("TeamManagement").has("project/data/teammanagementdata"));
});

test("the list is the game's", { skip: !GAME && "F1M_GAME_UI is not set" }, () => {
    assert.deepEqual(ends, ofGame());
});
