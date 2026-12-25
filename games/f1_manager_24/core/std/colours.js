define(["require", "exports", "../lib/log"], function (require, exports, log) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    const HEX = /^#[0-9A-Fa-f]{6}$/;
    const KEY = /^team\.(\d{1,3})$/;
    const SUFFIXES = ["", "-filter", "-triplet", "-fanfare1", "-fanfare1-filter", "-fanfare1-triplet", "-fanfare2", "-fanfare2-filter", "-fanfare2-triplet"];

    // The game's own sheets write these backgrounds of Red Bull's and Sauber's slots as fixed colours, not as the slot's variables.
    const FIXED_SLOTS = [3, 9];
    const FIXED_TILES = [
        ".TeamLabel_teamIconContainer.team#",
        ".TeamIconToggle_teamColorBackground.focused.team#",
        ".TeamIconToggle_teamColorBackground.toggled.team#",
        ".TeamIconToggle_teamColorBackground.casStyle.toggled.team#",
        ".TeamIconToggle_iconBackground.toggled.team#",
        ".CASTeamIcon_teamColorBackground.focused.team#",
        ".CASTeamIcon_teamColorBackground.toggled.team#",
        ".DescriptionButton_iconContainer.focused.saveDataAutoSave.team#",
        ".DescriptionButton_iconContainer.mouseOnly.hover.saveDataAutoSave.team#",
    ];
    const FIXED_BAR = ".RaceStandingsRow_teamColor.isInCamera.team#";

    // Slots whose logo the game paints in one fixed colour on the team's tile, with the record's colour of that tile.
    const PAINTED_LOGOS = { 2: "primary", 5: "primary", 6: "primary", 7: "primary", 8: "fanfare2", 10: "primary" };

    let Color = null;
    let target = null;
    let addSheet = null;
    let sheet = null;
    let sheetCss = "";
    const stacks = new Map();

    function install(colorFactory, body, addStyle) {
        Color = typeof colorFactory === "function" ? colorFactory : null;
        target = body && body.style ? body.style : null;
        addSheet = typeof addStyle === "function" ? addStyle : null;
        sheet = null;
        sheetCss = "";
    }

    function luminance(hex) {
        const n = parseInt(hex.slice(1), 16);
        const [r, g, b] = [n >> 16, (n >> 8) & 255, n & 255].map((v) => v / 255 <= 0.04045 ? v / 255 / 12.92 : Math.pow((v / 255 + 0.055) / 1.055, 2.4));
        return 0.2126 * r + 0.7152 * g + 0.0722 * b;
    }

    // Black or white, whichever has the higher contrast ratio on the tile.
    function logoRule(slot) {
        const stack = stacks.get(slot);
        const data = stack[stack.length - 1].data;
        const tile = data[PAINTED_LOGOS[slot]] || data.fanfare1 || data.primary;
        if (!/^#[0-9A-F]{6}$/i.test(tile))
            return "";
        const l = luminance(tile);
        const ink = (l + 0.05) / 0.05 > 1.05 / (l + 0.05) ? "black" : "white";
        return "body .TeamLogo_root.hasTeamColorBackground.team" + slot + " { filter: var(--" + ink + "Color-filter); }";
    }

    // "body " puts each rule above the game's, whose sheets may load after this one.
    function refreshTiles() {
        const css = FIXED_SLOTS.filter((slot) => stacks.has(slot)).map((slot) => {
            const at = (selector) => "body " + selector.replace("#", slot);
            return FIXED_TILES.map(at).join(", ") + " { background-color: var(--team" + slot + "-fanfare1); }\n"
                + at(FIXED_BAR) + " { background-color: var(--team" + slot + "); }";
        }).concat(Object.keys(PAINTED_LOGOS).map(Number).filter((slot) => stacks.has(slot)).map(logoRule)).filter(Boolean).join("\n");
        if (!addSheet || css === sheetCss)
            return;
        try {
            if (sheet)
                sheet.set(css);
            else
                sheet = addSheet(css, "core-colours");
            sheetCss = css;
        }
        catch (e) {
            log.core.error("cannot set the team tile colours", e);
        }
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
        }
        else {
            write(slot, stack[stack.length - 1].data);
        }
        refreshTiles();
    }

    // The colour the slot's record gives it now, as #RRGGBB, or null for the stock one.
    function primary(slot) {
        const stack = stacks.get(slot);
        return stack && stack.length ? String(stack[stack.length - 1].data.primary).toUpperCase() : null;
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

    // Records for the teams a season colours only in its career record's team list: a slot the season has no colour record for,
    // in another colour than the stock one.
    function fromCareers(types, records, stock) {
        const out = [];
        const has = (type, key) => records.some((r) => {
            const when = r.when || (r.data && r.data.when);
            const wanted = when && when.career !== undefined && when.career !== null ? [].concat(when.career) : null;
            return r.key === key && (wanted ? wanted.includes(type.id) || r.addon === type.addon && wanted.includes(type.key) : r.addon === type.addon);
        });
        for (const type of types) {
            for (const t of Array.isArray(type.teams) ? type.teams : []) {
                const own = String(t && t.colour).toUpperCase();
                const known = t && stock[t.team];
                const key = "team." + (t && t.team);
                if (known && HEX.test(own) && own !== known && !has(type, key))
                    out.push({ id: type.id + "#" + key, addon: type.addon, key, when: { career: type.id }, data: { primary: own, fanfare1: own, fanfare2: "#FFFFFF" } });
            }
        }
        return out;
    }

    exports.install = install;
    exports.fromCareers = fromCareers;
    exports.set = set;
    exports.primary = primary;
    exports.slotOf = slotOf;
    exports.SUFFIXES = SUFFIXES;
    exports.active = () => Array.from(stacks.keys());
});
