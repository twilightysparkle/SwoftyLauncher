define(["require", "exports", "../lib/log"], function (require, exports, log) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    const HEX = /^#[0-9A-Fa-f]{6}$/;
    const KEY = /^team\.(\d{1,3})$/;
    const SUFFIXES = ["", "-filter", "-triplet", "-fanfare1", "-fanfare1-filter", "-fanfare1-triplet", "-fanfare2", "-fanfare2-filter", "-fanfare2-triplet"];

    let Color = null;
    let target = null;
    const stacks = new Map();

    function install(colorFactory, body) {
        Color = typeof colorFactory === "function" ? colorFactory : null;
        target = body && body.style ? body.style : null;
    }

    function slotOf(key) {
        const m = KEY.exec(String(key));
        return m ? Number(m[1]) : null;
    }

    function write(slot, data) {
        const name = "--team" + slot;
        const put = (suffix, hex) => {
            const colour = Color(hex);
            if (!colour)
                throw new Error("not a colour: " + hex);
            target.setProperty(name + suffix, colour.toCSSHex());
            target.setProperty(name + suffix + "-filter", colour.toColorMatrix());
            target.setProperty(name + suffix + "-triplet", colour.toTriplet());
        };
        put("", data.primary);
        put("-fanfare1", data.fanfare1 || data.primary);
        put("-fanfare2", data.fanfare2 || data.fanfare1 || data.primary);
    }

    function clear(slot) {
        for (const suffix of SUFFIXES)
            target.removeProperty("--team" + slot + suffix);
    }

    function refresh(slot) {
        const stack = stacks.get(slot);
        if (!stack || !stack.length) {
            stacks.delete(slot);
            clear(slot);
            return;
        }
        write(slot, stack[stack.length - 1].data);
    }

    function set(key, data, owner) {
        const slot = slotOf(key);
        if (slot === null || !data || !HEX.test(String(data.primary))) {
            log.core.warn("colour record " + key + " from " + owner + " needs a key team.<TeamID> and a #RRGGBB primary");
            return null;
        }
        for (const f of ["fanfare1", "fanfare2"]) {
            if (data[f] !== undefined && !HEX.test(String(data[f]))) {
                log.core.warn("colour record " + key + " from " + owner + " has a " + f + " that is not #RRGGBB");
                return null;
            }
        }
        if (!Color || !target) {
            log.core.warn("colour record " + key + " from " + owner + ": the page has no colour helper, so the stock colours stay");
            return null;
        }
        const entry = { owner, data: { primary: data.primary, fanfare1: data.fanfare1, fanfare2: data.fanfare2 } };
        if (!stacks.has(slot))
            stacks.set(slot, []);
        stacks.get(slot).push(entry);
        refresh(slot);
        return {
            remove() {
                const stack = stacks.get(slot);
                const at = stack ? stack.indexOf(entry) : -1;
                if (at < 0)
                    return;
                stack.splice(at, 1);
                refresh(slot);
            },
        };
    }

    exports.install = install;
    exports.set = set;
    exports.slotOf = slotOf;
    exports.SUFFIXES = SUFFIXES;
    exports.active = () => Array.from(stacks.keys());
});
