define(["require", "exports", "../lib/log"], function (require, exports, log) {
    "use strict";
    Object.defineProperty(exports, "__esModule", { value: true });

    const strings = new Map();
    const texts = new Map();
    let System = null;
    let Localisation = null;
    let swap = null;

    const CULTURES = ["en", "ja", "de", "fr", "es", "pt", "ru", "ko", "it", "nl", "fi", "sv", "nb", "da", "pl", "zh-Hans", "zh-Hant", "th", "tr", "hu", "cs"];
    const CODES = { cz: "cs", no: "nb", zh: "zh-Hans" };
    const LATIN_AMERICA = ["Argentina", "Bolivia", "Chile", "Colombia", "CostaRica", "Cuba", "DominicanRepublic", "Ecuador", "ElSalvador", "Guatemala", "Honduras", "Mexico", "Nicaragua", "Panama", "Paraguay", "Peru", "PuertoRico", "Uruguay", "Venezuela"];
    const CULTURE_MS = 2000;
    let cached = { culture: "en", at: -Infinity };

    function cultureOf(language, locale, system) {
        let c = typeof language === "number" ? CULTURES[language] : undefined;
        if (!c) {
            const code = system && system.LanguageCode ? system.LanguageCode[language] : language;
            c = typeof code === "string" && code !== "unknown" ? (CODES[code] || code) : "en";
        }
        if (c === "es" && system && system.Locale && LATIN_AMERICA.indexOf(system.Locale[locale]) >= 0)
            c = "es-MX";
        return c;
    }

    function language() {
        const now = Date.now();
        if (now - cached.at < CULTURE_MS)
            return cached.culture;
        let c = "en";
        try {
            if (System && typeof System.getLanguage === "function")
                c = cultureOf(System.getLanguage(), typeof System.getLocale === "function" ? System.getLocale() : null, System);
        }
        catch (e) {
            c = "en";
        }
        cached = { culture: c, at: now };
        return c;
    }

    function candidates(culture) {
        const out = [culture];
        let c = culture;
        while (c.lastIndexOf("-") > 0) {
            c = c.slice(0, c.lastIndexOf("-"));
            out.push(c);
        }
        if (out.indexOf("en") < 0)
            out.push("en");
        return out;
    }

    function lookup(key) {
        const entry = strings.get(key);
        if (!entry)
            return undefined;
        for (const c of candidates(language())) {
            if (typeof entry.data[c] === "string")
                return entry.data[c];
        }
        return undefined;
    }

    function tokenOf(str) {
        return typeof str === "string" && str.length > 2 && str.charAt(0) === "[" && str.charAt(str.length - 1) === "]" ? str.slice(1, -1) : null;
    }

    const STRING_LITERAL = /^\[STRING_LITERAL:Value=\|([^|]*)\|\]$/;

    function unresolved(out, raw) {
        return out === raw || (out.length > 1 && out.charAt(0) === "!" && out.charAt(out.length - 1) === "!");
    }

    function display(raw) {
        if (typeof raw !== "string" || raw === "")
            return { value: null, ok: true };
        if (tokenOf(raw) === null)
            return { value: raw, ok: true };
        let out = null;
        let ok = true;
        try {
            out = Localisation && typeof Localisation.translate === "function" ? Localisation.translate(raw) : null;
        }
        catch (e) {
            ok = false;
        }
        if (typeof out === "string" && out !== "" && !unresolved(out, raw))
            return { value: out, ok: true };
        const m = STRING_LITERAL.exec(raw);
        if (m)
            return { value: m[1], ok: true };
        return { value: raw, ok: ok && !!Localisation };
    }

    function literal(text) {
        return "|" + String(text).replace(/[|\[\]]/g, "") + "|";
    }

    function nested(str) {
        if (str.indexOf("[", 1) < 0)
            return null;
        let changed = false;
        const inner = str.slice(1, -1).replace(/\[([A-Za-z0-9_]+)\]/g, (whole, key) => {
            const value = lookup(key);
            if (value === undefined)
                return whole;
            changed = true;
            return literal(value);
        });
        return changed ? "[" + inner + "]" : null;
    }

    function install(localisation, system) {
        System = system || null;
        Localisation = localisation || null;
        if (!Localisation || typeof Localisation.translate !== "function" || Localisation.translate.__swofty)
            return !!(Localisation && Localisation.translate && Localisation.translate.__swofty);
        const translate = Localisation.translate;
        const wrapped = function (str) {
            let key = strings.size || swap ? tokenOf(str) : null;
            let args = arguments;
            if (key !== null && swap) {
                let to = null;
                try {
                    to = swap(key);
                }
                catch (e) { }
                if (typeof to === "string" && to) {
                    key = to;
                    str = "[" + to + "]";
                    args = [str];
                }
            }
            if (key !== null && strings.size) {
                const value = lookup(key);
                if (value !== undefined)
                    return value;
                const rewritten = nested(str);
                if (rewritten !== null)
                    return translate.call(this, rewritten);
            }
            return translate.apply(this, args);
        };
        wrapped.__swofty = true;
        Localisation.translate = wrapped;
        const exists = Localisation.doesTextSymbolExist;
        if (typeof exists === "function") {
            const wrappedExists = function (id) {
                const key = tokenOf(id) || id;
                if (strings.has(key))
                    return true;
                return exists.apply(this, arguments);
            };
            wrappedExists.__swofty = true;
            Localisation.doesTextSymbolExist = wrappedExists;
        }
        return true;
    }

    function set(key, data, owner) {
        if (typeof key !== "string" || !key || !data || typeof data !== "object") {
            log.core.warn("string record " + key + " from " + owner + " has no text");
            return null;
        }
        const previous = strings.get(key);
        if (previous && previous.owner !== owner)
            log.core.warn("string " + key + ": " + owner + " replaces " + previous.owner);
        const entry = { owner, data };
        strings.set(key, entry);
        return { remove() { if (strings.get(key) === entry) strings.delete(key); } };
    }

    function text(value) {
        const s = value === undefined || value === null ? "" : String(value);
        if (s === "" || tokenOf(s) !== null)
            return s;
        let key = texts.get(s);
        if (!key) {
            key = "SWOFTY_TEXT_" + texts.size;
            texts.set(s, key);
            strings.set(key, { owner: "core", data: { en: s } });
        }
        return "[" + key + "]";
    }

    function removeOwner(owner) {
        for (const [key, entry] of Array.from(strings.entries())) {
            if (entry.owner === owner)
                strings.delete(key);
        }
    }

    function swapDuring(Component, fn) {
        const proto = Component && Component.prototype;
        if (!proto || typeof proto.render !== "function" || typeof fn !== "function")
            return false;
        if (proto.render.__swoftySwap)
            return true;
        const render = proto.render;
        const wrapped = function () {
            const previous = swap;
            swap = fn;
            try {
                return render.apply(this, arguments);
            }
            finally {
                swap = previous;
            }
        };
        wrapped.__swoftySwap = true;
        proto.render = wrapped;
        return true;
    }

    exports.install = install;
    exports.swapDuring = swapDuring;
    exports.set = set;
    exports.text = text;
    exports.removeOwner = removeOwner;
    exports.lookup = lookup;
    exports.nested = nested;
    exports.display = display;
    exports.language = language;
    exports.cultureOf = cultureOf;
    exports.candidates = candidates;
    exports.keys = () => Array.from(strings.keys());
});
