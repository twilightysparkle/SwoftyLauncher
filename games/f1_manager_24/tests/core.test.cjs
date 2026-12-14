"use strict";
const test = require("node:test");
const assert = require("node:assert");
const fs = require("node:fs");
const path = require("node:path");

const CORE = path.join(__dirname, "..", "core");

function stub() {
    const target = function () {};
    return new Proxy(target, {
        get: (_, key) => (key === Symbol.toPrimitive ? () => "" : key === "then" ? undefined : stub()),
        apply: () => stub(),
        construct: () => stub(),
    });
}

function loader() {
    const cache = new Map();
    const load = (file) => {
        if (cache.has(file))
            return cache.get(file);
        const exports = {};
        cache.set(file, exports);
        let factory = null;
        let deps = null;
        const define = (list, fn) => { deps = list; factory = fn; };
        new Function("define", fs.readFileSync(file, "utf8"))(define);
        assert.ok(factory, file + " defines nothing");
        const args = deps.map((dep) => {
            if (dep === "require")
                return () => stub();
            if (dep === "exports")
                return exports;
            return load(path.join(path.dirname(file), dep + ".js"));
        });
        assert.strictEqual(factory.length, deps.length, path.basename(file) + ": parameters do not match dependencies");
        factory.apply(null, args);
        return exports;
    };
    return load;
}

test("core.js loads against the real lib and std modules and createStd builds an addon's std", () => {
    const window = stub();
    const globals = {
        window,
        document: stub(),
        navigator: { userAgent: "" },
        location: { href: "coui://x/", pathname: "/", search: "" },
        fetch: () => new Promise(() => {}),
        XMLHttpRequest: function () { return stub(); },
        setTimeout: () => 0,
        clearTimeout() {},
        setInterval: () => 0,
        clearInterval() {},
        requestAnimationFrame: () => 0,
        console: { log() {}, warn() {}, error() {}, info() {} },
    };
    const names = Object.keys(globals);
    const original = names.map((n) => Object.getOwnPropertyDescriptor(globalThis, n));
    for (const n of names)
        Object.defineProperty(globalThis, n, { value: globals[n], configurable: true, writable: true });
    try {
        const core = loader()(path.join(CORE, "core.js"));
        assert.strictEqual(typeof core.stdFor, "function");
        const std = core.stdFor("test.addon");
        assert.strictEqual(std.addon.id, "test.addon");
        assert.strictEqual(typeof std.career, "object");
    }
    finally {
        names.forEach((n, i) => {
            if (original[i])
                Object.defineProperty(globalThis, n, original[i]);
            else
                delete globalThis[n];
        });
    }
});

test("a core.js whose factory lacks a parameter is rejected by the loader", () => {
    const source = fs.readFileSync(path.join(CORE, "core.js"), "utf8");
    const broken = source.replace("images, colours, fonts, elements", "images, fonts, elements");
    assert.notStrictEqual(broken, source);
    const tmp = fs.mkdtempSync(path.join(require("node:os").tmpdir(), "core-"));
    try {
        fs.cpSync(CORE, tmp, { recursive: true });
        fs.writeFileSync(path.join(tmp, "core.js"), broken);
        assert.throws(() => loader()(path.join(tmp, "core.js")), /parameters do not match dependencies/);
    }
    finally {
        fs.rmSync(tmp, { recursive: true, force: true });
    }
});
