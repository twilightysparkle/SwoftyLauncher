// The rows of the SWOFTY menu's Addons tab for one addon: its `option` records that are not hidden, as the menu draws
// them, then a read-only row for each value that has no record. A `text` option is read-only text in the menu, so it
// is listed as `fixed`.
define(["require", "exports"], function (require, exports) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    function choices(values) {
        if (!Array.isArray(values))
            return [];
        return values.map((v) => typeof v === "object" && v ? { value: v.value, label: String(v.label || v.value) } : { value: v, label: String(v) });
    }

    function forMenu(defs, values) {
        const out = [];
        const seen = new Set();
        for (const r of defs) {
            const d = r.data;
            seen.add(r.key);
            if (d.hidden)
                continue;
            out.push({ key: r.key, type: d.type === "text" ? "fixed" : d.type, label: String(d.label || r.key), description: d.description || "", value: values[r.key], values: choices(d.values), min: d.min, max: d.max, step: d.step || 1 });
        }
        for (const key of Object.keys(values)) {
            if (seen.has(key))
                continue;
            const v = values[key];
            out.push({ key, type: typeof v === "boolean" ? "toggle" : "fixed", label: key, description: "", value: v, values: [] });
        }
        return out;
    }

    exports.forMenu = forMenu;
});
