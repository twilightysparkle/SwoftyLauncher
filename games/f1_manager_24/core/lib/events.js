// A small event bus. Every listener has an owner (an addon id or "core") so a failed addon's listeners can be
// removed together, and a listener that throws is logged under its owner and never stops the others.
define(["require", "exports", "./log"], function (require, exports, log) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    class Bus {
        constructor() {
            this.listeners = new Map();
            this.onListen = null;
        }
        on(name, callback, owner) {
            if (typeof callback !== "function")
                throw new TypeError("on(" + name + "): the listener is not a function");
            let list = this.listeners.get(name);
            if (!list) {
                list = [];
                this.listeners.set(name, list);
            }
            const entry = { callback, owner: owner || "core" };
            list.push(entry);
            if (this.onListen)
                this.onListen(name);
            return {
                remove: () => {
                    const current = this.listeners.get(name);
                    const i = current ? current.indexOf(entry) : -1;
                    if (i >= 0)
                        current.splice(i, 1);
                },
            };
        }
        count(name) {
            const list = this.listeners.get(name);
            return list ? list.length : 0;
        }
        emit(name, payload) {
            const list = this.listeners.get(name);
            if (!list || !list.length)
                return;
            for (const entry of list.slice()) {
                if (!list.includes(entry))
                    continue;
                try {
                    const result = entry.callback(payload);
                    if (result && typeof result.then === "function")
                        Promise.resolve(result).catch((e) => log.scoped(entry.owner).error("listener for " + name + " failed", e));
                }
                catch (e) {
                    log.scoped(entry.owner).error("listener for " + name + " failed", e);
                }
            }
        }
        removeOwner(owner) {
            for (const list of this.listeners.values()) {
                for (let i = list.length - 1; i >= 0; --i) {
                    if (list[i].owner === owner)
                        list.splice(i, 1);
                }
            }
        }
    }

    exports.Bus = Bus;
    exports.bus = new Bus();
});
