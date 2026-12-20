"use strict";
const test = require("node:test");
const assert = require("node:assert");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const HOOK = fs.readFileSync(path.join(__dirname, "..", "core", "hook", "RequireConfig.js"), "utf8");
const STOCK = "var require = {\r\n    baseUrl: 'js/',\r\n    paths: {}\r\n};\r\n//# sourceMappingURL=RequireConfig.js.map";

function view(source) {
    const calls = [];
    const timers = [];
    const ctx = {
        console: { warn() {} },
        Promise,
        setTimeout: (fn, ms) => timers.push({ fn, ms }),
        document: {
            getElementsByTagName: () => [
                { getAttribute: () => null },
                { getAttribute: (a) => (a === "data-main" ? "project/apps/FrontendApp.js" : null) },
            ],
        },
    };
    ctx.window = ctx;
    vm.createContext(ctx);
    vm.runInContext(source, ctx);
    const cfg = ctx.require;
    ctx.require = (deps, ok, fail) => calls.push({ deps: [...deps], ok, fail });
    return { cfg, calls, timers, ctx };
}

function bootCore(v, core) {
    v.cfg.callback();
    assert.deepStrictEqual(v.calls[0].deps, ["swofty/core"]);
    v.calls[0].ok(core || { early: Promise.resolve() });
    return new Promise((r) => setImmediate(r));
}

test("alone, the loader holds the view's app back until the core is early, then starts it", async () => {
    const v = view(HOOK);
    assert.strictEqual(v.cfg.baseUrl, "js/");
    assert.deepStrictEqual({ ...v.cfg.paths }, { swofty: "../swofty" });
    assert.strictEqual(v.cfg.skipDataMain, true);
    assert.strictEqual(v.cfg.deps, undefined);
    await bootCore(v);
    assert.strictEqual(v.calls.length, 2);
    assert.deepStrictEqual(v.calls[1].deps, ["project/apps/FrontendApp"]);
    assert.strictEqual(v.calls[1].ok, undefined);
    v.timers[0].fn();
    assert.strictEqual(v.calls.length, 2, "the 4 s limit starts the app once only");
});

test("behind the game's own config the loader is what it was", async () => {
    const v = view(STOCK + "\n;\n" + HOOK);
    assert.deepStrictEqual({ ...v.cfg.paths }, { swofty: "../swofty" });
    await bootCore(v);
    assert.deepStrictEqual(v.calls[1].deps, ["project/apps/FrontendApp"]);
});

test("behind a UI mod's config the loader keeps its paths, settings, deps and callback", async () => {
    const theirs =
        "var require = { baseUrl: 'js/', paths: { swap: '../swap' }, shim: { a: {} }, deps: ['swap/main'], " +
        "callback: function () { window.theirs = Array.prototype.slice.call(arguments); } };";
    const v = view(theirs + "\n;\n" + HOOK);
    assert.deepStrictEqual({ ...v.cfg.paths }, { swap: "../swap", swofty: "../swofty" });
    assert.ok(v.cfg.shim.a);
    assert.strictEqual(v.cfg.deps, undefined, "their deps wait for the core with the app, as they waited for nothing but the app");
    await bootCore(v);
    assert.deepStrictEqual(v.calls[1].deps, ["swap/main", "project/apps/FrontendApp"]);
    v.calls[1].ok("swap", "app");
    assert.deepStrictEqual([...v.ctx.theirs], ["swap", "app"]);
});

test("a mod that holds the app back itself keeps it held back, and its deps still load", async () => {
    const v = view("var require = { skipDataMain: true, deps: ['mine/boot'] };\n;\n" + HOOK);
    await bootCore(v);
    assert.deepStrictEqual(v.calls[1].deps, ["mine/boot"]);
});

test("a requirejs config object counts like a require one", async () => {
    const v = view("var requirejs = { paths: { r: '../r' } };\n;\n" + HOOK);
    assert.deepStrictEqual({ ...v.cfg.paths }, { r: "../r", swofty: "../swofty" });
});

test("a second copy of the loader leaves the first alone", async () => {
    const v = view(HOOK + "\n;\n" + HOOK);
    assert.strictEqual(v.timers.length, 1);
    await bootCore(v);
    assert.strictEqual(v.calls.length, 2);
});

test("a core that fails to load starts the app at once", async () => {
    const v = view(HOOK);
    v.cfg.callback();
    v.calls[0].fail(new Error("404"));
    assert.deepStrictEqual(v.calls[1].deps, ["project/apps/FrontendApp"]);
});
