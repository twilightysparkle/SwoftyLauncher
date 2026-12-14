// Stock game modules, loaded through the game's own AMD loader without ever throwing: a module that is missing or
// fails resolves to null after a timeout instead of stopping the core.
define(["require", "exports", "./log"], function (require, exports, log) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    const TIMEOUT_MS = 8000;
    const cache = new Map();
    const loaded = new Map();

    function load(id, timeoutMs) {
        if (cache.has(id))
            return cache.get(id);
        const promise = new Promise((resolve) => {
            let done = false;
            const finish = (module, error) => {
                if (done)
                    return;
                done = true;
                clearTimeout(timer);
                if (module === undefined || module === null) {
                    log.core.warn("game module " + id + " is not available" + (error ? ": " + (error.message || error) : ""));
                    resolve(null);
                    return;
                }
                loaded.set(id, module);
                resolve(module);
            };
            const timer = setTimeout(() => finish(null, "timed out"), timeoutMs || TIMEOUT_MS);
            try {
                require([id], (module) => finish(module), (error) => finish(null, error));
            }
            catch (e) {
                finish(null, e);
            }
        });
        cache.set(id, promise);
        return promise;
    }

    function loadAll(ids, timeoutMs) {
        return Promise.all(ids.map((id) => load(id, timeoutMs))).then((modules) => {
            const out = {};
            ids.forEach((id, i) => { out[id] = modules[i]; });
            return out;
        });
    }

    function peek(id) {
        if (loaded.has(id))
            return loaded.get(id);
        try {
            const module = require(id);
            if (module) {
                loaded.set(id, module);
                return module;
            }
        }
        catch (e) { }
        return null;
    }

    exports.load = load;
    exports.loadAll = loadAll;
    exports.peek = peek;
});
