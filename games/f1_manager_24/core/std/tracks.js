// Track ids without a stock track of their own (the free slots 8 and 16, 27, 28 and 29 up): the game's per-track UI
// code knows only the stock ids, so the core answers for a track record's `base` there (StageManager's night check,
// which every weather icon goes through, and TrackUtil's country token). Ids 27 and 29 up exist in the game only
// through Swofty Std native's track.slots: the core uses them (here, in Create a Season and for flags and photos)
// only while track.slots is "ok", and 29 up only for the ids track.slots says it added.
define(["require", "exports", "../lib/log"], function (require, exports, log) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    const FREE_SLOTS = [8, 16, 28];
    const FIRST_STOCK = 1;
    const LAST_STOCK = 26;
    const bases = new Map();
    let slots = { status: null, ids: new Set() };

    function needsSlots(id) {
        const n = Number(id);
        return n === 27 || n >= 29;
    }

    function allowed(id) {
        const n = Number(id);
        if (!needsSlots(n))
            return true;
        return slots.status === "ok" && (n === 27 || slots.ids.has(n));
    }

    function available(id) {
        const n = Number(id);
        if (!needsSlots(n))
            return true;
        return slots.status === null || allowed(n);
    }

    function takesBase(id, base) {
        const n = Number(id);
        const b = Number(base);
        return n !== b && b >= FIRST_STOCK && b <= LAST_STOCK && (FREE_SLOTS.indexOf(n) >= 0 || needsSlots(n));
    }

    function setBase(id, base, owner) {
        const key = Number(id);
        const previous = bases.get(key);
        if (previous && previous.owner !== owner)
            log.core.warn("base of track " + key + ": " + owner + " replaces " + previous.owner);
        const entry = { owner, base: Number(base) };
        bases.set(key, entry);
        return { remove() { if (bases.get(key) === entry) bases.delete(key); } };
    }

    function baseOf(id) {
        const entry = bases.get(Number(id));
        return entry && allowed(id) ? entry.base : null;
    }

    function wrapFirst(target, name) {
        const original = target && target[name];
        if (typeof original !== "function")
            return false;
        if (original.__swoftyBase)
            return true;
        const wrapped = function () {
            const base = baseOf(arguments[0]);
            if (base === null)
                return original.apply(this, arguments);
            const args = Array.prototype.slice.call(arguments);
            args[0] = base;
            return original.apply(this, args);
        };
        wrapped.__swoftyBase = true;
        target[name] = wrapped;
        return true;
    }

    function installTrackUtil(TrackUtil) {
        return wrapFirst(TrackUtil, "getTrackName");
    }

    function installStageManager(module) {
        return wrapFirst(module && module.StageManager, "isNightTimeSession");
    }

    function setSlots(status, list) {
        const ids = new Set();
        if (status === "ok" && Array.isArray(list)) {
            for (const t of list) {
                if (t && typeof t.id === "number" && t.id >= 29)
                    ids.add(t.id);
            }
        }
        slots = { status: typeof status === "string" ? status : null, ids };
    }

    exports.needsSlots = needsSlots;
    exports.allowed = allowed;
    exports.available = available;
    exports.takesBase = takesBase;
    exports.setBase = setBase;
    exports.baseOf = baseOf;
    exports.installTrackUtil = installTrackUtil;
    exports.installStageManager = installStageManager;
    exports.setSlots = setSlots;
    exports.slotStatus = () => slots.status;
    exports.slotIds = () => Array.from(slots.ids);
});
