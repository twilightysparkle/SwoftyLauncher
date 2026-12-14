// Render guards. The game's Preact (an 8.x fork) has no error boundaries, and a render that throws leaves its render
// queue stuck, which freezes every screen of the view. Every component an addon renders through the API's `h` is
// swapped for a subclass (or wrapper) that catches errors in render and the lifecycle methods, logs them under the
// addon and renders nothing instead.
define(["require", "exports", "./log"], function (require, exports, log) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    const LIFECYCLE = ["componentWillMount", "componentDidMount", "componentWillReceiveProps", "shouldComponentUpdate", "componentWillUpdate", "componentDidUpdate", "componentWillUnmount"];
    const caches = new Map();
    const reported = new WeakSet();

    function report(owner, what, type, error) {
        const key = type || report;
        if (reported.has(key) && what === "render")
            return;
        if (what === "render")
            reported.add(key);
        log.scoped(owner).error((type && (type.displayName || type.name) || "component") + " " + what + " failed", error);
    }

    function isClass(type) {
        return typeof type === "function" && !!type.prototype && typeof type.prototype.render === "function";
    }

    function guardType(preact, type, owner) {
        if (typeof type !== "function" || type.__swoftyGuard)
            return type;
        let cache = caches.get(owner);
        if (!cache) {
            cache = new WeakMap();
            caches.set(owner, cache);
        }
        const hit = cache.get(type);
        if (hit)
            return hit;
        let guarded;
        if (isClass(type)) {
            guarded = class extends type {
                render() {
                    try {
                        return super.render.apply(this, arguments);
                    }
                    catch (e) {
                        report(owner, "render", type, e);
                        return null;
                    }
                }
            };
            for (const name of LIFECYCLE) {
                if (typeof type.prototype[name] !== "function")
                    continue;
                Object.defineProperty(guarded.prototype, name, {
                    configurable: true,
                    writable: true,
                    value: function () {
                        try {
                            return type.prototype[name].apply(this, arguments);
                        }
                        catch (e) {
                            report(owner, name, type, e);
                            return name === "shouldComponentUpdate" ? true : undefined;
                        }
                    },
                });
            }
            try {
                Object.defineProperty(guarded, "name", { value: type.name });
            }
            catch (e) { }
        }
        else if (preact && typeof preact.Component === "function") {
            guarded = class extends preact.Component {
                shouldComponentUpdate() {
                    return true;
                }
                render(props, state, context) {
                    try {
                        return type.call(this, props, context);
                    }
                    catch (e) {
                        report(owner, "render", type, e);
                        return null;
                    }
                }
            };
            if (type.defaultProps)
                guarded.defaultProps = type.defaultProps;
            try {
                Object.defineProperty(guarded, "name", { value: type.name });
            }
            catch (e) { }
        }
        else {
            guarded = function (props, context) {
                try {
                    return type.call(this, props, context);
                }
                catch (e) {
                    report(owner, "render", type, e);
                    return null;
                }
            };
            if (type.defaultProps)
                guarded.defaultProps = type.defaultProps;
            try {
                Object.defineProperty(guarded, "name", { value: type.name });
            }
            catch (e) { }
        }
        guarded.__swoftyGuard = true;
        cache.set(type, guarded);
        return guarded;
    }

    function guardedH(preact, owner) {
        return function (type) {
            const args = Array.prototype.slice.call(arguments);
            if (typeof type === "function")
                args[0] = guardType(preact, type, owner);
            return preact.h.apply(null, args);
        };
    }

    function guardedPreact(preact, owner) {
        const h = guardedH(preact, owner);
        const out = Object.create(preact);
        out.h = h;
        out.createElement = h;
        return out;
    }

    exports.guardType = guardType;
    exports.guardedH = guardedH;
    exports.guardedPreact = guardedPreact;
    exports.isClass = isClass;
});
