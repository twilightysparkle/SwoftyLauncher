define(["require", "exports", "../lib/log", "../lib/style"], function (require, exports, log, style) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    const GAME_FONTS = ["F1Font", "DisplayFont", "ParagraphFont"];
    const NAME = /^[A-Za-z0-9 _-]+$/;

    function token(value, fallback) {
        const text = String(value === undefined || value === null ? fallback : value);
        return NAME.test(text) ? text : fallback;
    }

    function face(family, url, weight, fontStyle) {
        const name = /\s/.test(family) ? "'" + family + "'" : family;
        return "@font-face { font-family: " + name + "; src: url(\"" + String(url).replace(/"/g, "%22") + "\"); font-weight: " + token(weight, "normal") + "; font-style: " + token(fontStyle, "normal") + "; }";
    }

    function register(family, files, owner) {
        if (typeof family !== "string" || !NAME.test(family)) {
            log.core.warn("font record " + family + " from " + owner + ": the family must be letters, digits, spaces, '-' or '_'");
            return null;
        }
        const list = (files || []).filter((f) => f && typeof f.url === "string" && f.url);
        if (!list.length) {
            log.core.warn("font " + family + " from " + owner + " has no file");
            return null;
        }
        if (GAME_FONTS.indexOf(family) >= 0)
            log.core.warn("font " + family + " from " + owner + " replaces the game's own " + family);
        return style.text(list.map((f) => face(family, f.url, f.weight, f.style)).join("\n"), owner);
    }

    exports.GAME_FONTS = GAME_FONTS;
    exports.register = register;
});
