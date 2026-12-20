// DataStore helpers that never throw: reads return a fallback, watches are DataStore listeners where the game's
// DataStoreHelper exists and polled values otherwise.
define(["require", "exports", "./log"], function (require, exports, log) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    let DS = null;
    let Helper = null;
    const polled = new Set();

    function attach(dataStore, dataStoreHelper) {
        DS = dataStore || null;
        Helper = dataStoreHelper && dataStoreHelper.DataStoreHelper ? dataStoreHelper.DataStoreHelper : null;
    }

    function path(context) {
        if (Array.isArray(context))
            return context.map(String);
        if (typeof context === "string")
            return context.split(".").filter(Boolean);
        return [];
    }

    function get(context, prop, fallback) {
        if (!DS)
            return fallback;
        try {
            const value = DS.getValue(path(context), prop);
            return value === undefined || value === null ? fallback : value;
        }
        catch (e) {
            return fallback;
        }
    }

    function getMany(context, props) {
        const out = {};
        if (!DS)
            return out;
        const p = path(context);
        try {
            const values = DS.getValues ? DS.getValues(p, props) : null;
            if (values && typeof values === "object") {
                for (const prop of props)
                    out[prop] = values[prop];
                return out;
            }
        }
        catch (e) { }
        for (const prop of props)
            out[prop] = get(p, prop, undefined);
        return out;
    }

    const tracked = new Map();
    const MAX_TRACKED = 64;

    function keyOf(context) {
        if (Array.isArray(context))
            return context.length ? String(context[context.length - 1]) : null;
        return context === undefined || context === null ? null : String(context);
    }

    function contexts(arg) {
        if (!Array.isArray(arg))
            return [];
        if (arg.every(Array.isArray))
            return arg;
        return [arg];
    }

    function applyChildren(keys, kind, arg) {
        const changed = contexts(arg).map(keyOf).filter((k) => k !== null);
        if (kind === "Added")
            return keys.concat(changed.filter((k) => keys.indexOf(k) < 0));
        if (kind === "Removed")
            return keys.filter((k) => changed.indexOf(k) < 0);
        return changed;
    }

    function listenChildren(parent, sort, onKeys) {
        if (!DS || typeof DS.getContextChildrenListener !== "function")
            return null;
        let keys = [];
        try {
            return DS.getContextChildrenListener(parent.slice(), (kind, arg) => {
                try {
                    keys = applyChildren(keys, kind, arg);
                    onKeys(keys.slice());
                }
                catch (e) {
                    log.core.error("data children callback failed", e);
                }
            }, sort || "", 0);
        }
        catch (e) {
            return null;
        }
    }

    function track(parent, sort) {
        const id = parent.join("\u0001") + "\u0002" + (sort || "");
        let entry = tracked.get(id);
        if (entry)
            return entry;
        entry = { keys: null };
        if (tracked.size < MAX_TRACKED) {
            // The module can load before the native store is ready. Retry a failed subscription on the next read.
            const listener = listenChildren(parent, sort, (keys) => { entry.keys = keys; });
            if (listener !== null && listener !== undefined)
                tracked.set(id, entry);
        }
        return entry;
    }

    function children(context, opts) {
        const parent = path(context);
        const entry = track(parent, opts && opts.sort);
        if (entry.keys)
            return entry.keys.slice();
        const out = [];
        const limit = opts && opts.limit || 32;
        const prop = opts && opts.prop;
        if (!prop)
            return out;
        for (let i = 0; i < limit; ++i) {
            if (get(parent.concat(String(i)), prop, undefined) !== undefined)
                out.push(String(i));
        }
        return out;
    }

    function watchChildren(context, callback, opts) {
        const parent = path(context);
        let removed = false;
        const id = listenChildren(parent, opts && opts.sort, (keys) => {
            if (!removed)
                safe(callback, keys);
        });
        return {
            remove() {
                if (removed)
                    return;
                removed = true;
                try {
                    if (id !== null && id !== undefined)
                        DS.releaseListener(id);
                }
                catch (e) { }
            },
        };
    }

    function same(a, b) {
        return a === b || (a !== a && b !== b);
    }

    function watch(context, prop, callback, options) {
        const p = path(context);
        const immediate = !options || options.immediate !== false;
        let removed = false;
        let helper = null;
        if (Helper && !(options && options.poll)) {
            try {
                helper = new Helper();
                helper.addPropertyListener(p, prop, (value) => {
                    if (!removed)
                        safe(callback, value);
                });
                if (immediate)
                    helper.getAllPropertiesNow();
            }
            catch (e) {
                // getAllPropertiesNow can fail after addPropertyListener has allocated a native listener.
                try { if (helper) helper.clear(); } catch (cleanupError) { }
                helper = null;
            }
        }
        if (helper) {
            return { remove() { removed = true; try { helper.clear(); } catch (e) { } } };
        }
        const entry = { context: p, prop, callback, last: undefined, first: true, immediate };
        polled.add(entry);
        pollEntry(entry);
        return { remove() { removed = true; polled.delete(entry); } };
    }

    function pollEntry(entry) {
        const value = get(entry.context, entry.prop, undefined);
        if (entry.first) {
            entry.first = false;
            entry.last = value;
            if (entry.immediate)
                safe(entry.callback, value);
            return;
        }
        if (!same(value, entry.last)) {
            entry.last = value;
            safe(entry.callback, value);
        }
    }

    function poll() {
        for (const entry of Array.from(polled)) {
            if (polled.has(entry))
                pollEntry(entry);
        }
    }

    function safe(callback, value) {
        try {
            callback(value);
        }
        catch (e) {
            log.core.error("data watch callback failed", e);
        }
    }

    exports.attach = attach;
    exports.available = () => !!DS;
    exports.raw = () => DS;
    exports.get = get;
    exports.getMany = getMany;
    exports.children = children;
    exports.watchChildren = watchChildren;
    exports.watch = watch;
    exports.poll = poll;
    exports.path = path;
});
